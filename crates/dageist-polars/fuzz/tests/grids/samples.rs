//! `Expr.sample` and `Expr.list.sample`, which take some of the values a column holds, or some of
//! those of each list, at random, held to Python and Polars over five grids, both ways.
//!
//! Python takes `n`, `fraction`, `with_replacement`, `shuffle` and `seed`, and refuses a call that
//! gives both `n` and `fraction` with a `ValueError` before it asks Polars, whatever the values, the
//! receiver, the table and the engine; a call that gives neither takes one value. Polars reads `n`
//! as a count it casts to an unsigned 32-bit whole number and `fraction` as a share, and draws the
//! values at random, so the cells compare the dtypes and the refusals and not the values: a seeded
//! and an unseeded sample are the same cell. `Expr.sample` reads `n` and `fraction` as one value; a
//! list's sample may be given a column, a count for each list.
//!
//! With replacement Polars draws all the values of a sample at once and refuses no size first, so no
//! cell asks one of more than the guard of `dageist_polars_fuzz::sample` counts: a count of more
//! than a thousand values, a fraction above 3, a size no number typed in or column of the tables
//! fixes, or more than two such samples in a document. An axis leaves each such cell out by name,
//! with the reason `SAMPLE_NOT_ASKED`, and asks the same numbers without replacement, where Polars
//! refuses a size past what it follows before it makes anything.
//!
//! What the grids cross, each in its own grid:
//!
//! - the forms: both entries, every column of the world as what the call follows in four forms,
//!   with neither `n` nor `fraction`, each given alone, both given, and a size that is a column, a
//!   cut, an arithmetic of a column, the length of the table, the first value of a column and a
//!   sum, each with `with_replacement` not set, false and true;
//! - the numbers: each of `n` and `fraction` given a number a quick run keeps of every kind, typed
//!   without a dtype and with each kind of dtype, with and without replacement;
//! - the flags: `shuffle` not set, true, false and none, `with_replacement` not set and true, a
//!   seed, and the size of the default and of two values;
//! - the places: every place an expression stands, over a column, one value and the first row, with
//!   seven calls that take the default, a count, the length of the table and fractions;
//! - the counts: a sample beside a column, a cut and another sample, on the sample's rows and on a
//!   table with none.
//!
//! Every grid asks each engine Polars runs the rows with, the one it picks, the in-memory one and
//! the streaming one, on a table of three rows and, beside it, on a table of none, as the tables
//! count a combination.
//!
//! What the axes leave out, and why, each on its axis:
//!
//! - `with_replacement` or `shuffle` given none or a text: Python refuses it with a `TypeError`;
//! - the seed edges, which `seeds.rs` crosses over every method that takes one;
//! - `n` written as none: a document holds no such argument;
//! - the places beyond the grid of the places, and the numbers beyond the grid of the numbers.

use dageist_editor::document::WalkRefusal;
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::doc::{self, call, chain, column, column_call, column_then, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::sample;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::Engine;
use serde_json::{Map, Value, json};

use super::rolling::{Form, Stand, given, known_unbuildable, select};

/// The entries the grids hold.
const SAMPLE: &str = "Expr.sample";
const LIST_SAMPLE: &str = "Expr.list.sample";

/// The rule that holds Python's refusal of a call that gives both `n` and `fraction`.
const BOTH: &str = "sample-takes-n-or-a-fraction";

/// A parameter that is a flag: not in the call, written as none, or set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flag {
    NotSet,
    Null,
    Set(bool),
}

impl Flag {
    fn json(self) -> Option<Value> {
        match self {
            Self::NotSet => None,
            Self::Null => Some(json!({ "flag": null })),
            Self::Set(set) => Some(doc::flag(set)),
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::NotSet => "not set",
            Self::Null => "none",
            Self::Set(true) => "true",
            Self::Set(false) => "false",
        }
    }
}

/// What a call of a sample is given.
#[derive(Debug, Clone)]
struct Given {
    n: Option<Value>,
    fraction: Option<Value>,
    with_replacement: Flag,
    shuffle: Flag,
    seed: Option<i64>,
}

impl Given {
    const fn neither() -> Self {
        Self {
            n: None,
            fraction: None,
            with_replacement: Flag::NotSet,
            shuffle: Flag::NotSet,
            seed: None,
        }
    }

    const fn gives_both(&self) -> bool {
        self.n.is_some() && self.fraction.is_some()
    }

    fn arguments(&self) -> Map<String, Value> {
        let mut arguments = Map::new();
        if let Some(n) = &self.n {
            arguments.insert("n".to_owned(), n.clone());
        }
        if let Some(fraction) = &self.fraction {
            arguments.insert("fraction".to_owned(), fraction.clone());
        }
        if let Some(flag) = self.with_replacement.json() {
            arguments.insert("with_replacement".to_owned(), flag);
        }
        if let Some(flag) = self.shuffle.json() {
            arguments.insert("shuffle".to_owned(), flag);
        }
        if let Some(seed) = self.seed {
            arguments.insert("seed".to_owned(), doc::integer(seed));
        }
        arguments
    }

    /// Whether the guard holds a case of a sample with these arguments back, on a table of three
    /// rows: the axes leave out each such cell by name.
    fn is_held(&self) -> bool {
        let text = doc::document(vec![doc::step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![chain(
                column_call("n"),
                vec![call(SAMPLE, Value::Object(self.arguments()))],
            )]) }),
        )]);
        let table = World::get().of(&["Int64"]);
        sample::past_what_is_asked(&text, &[&table], &[])
    }
}

/// A method and the column of the world that it takes as its own.
#[derive(Debug, Clone)]
struct Method {
    id: &'static str,
    receiver: &'static str,
}

fn methods() -> Choices<Method> {
    Choices::new("method")
        .with(
            SAMPLE,
            Method {
                id: SAMPLE,
                receiver: "Int64",
            },
        )
        .with(
            LIST_SAMPLE,
            Method {
                id: LIST_SAMPLE,
                receiver: "List(Int64)",
            },
        )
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

fn small(number: i64) -> Value {
    Written::Integer(number).expression(None)
}

fn share(number: f64) -> Value {
    Written::Float(number).expression(None)
}

fn null() -> Value {
    Written::Null.expression(None)
}

/// The sizes of one value a call is given, as a size `n`: a column, a cut of it, an arithmetic of it,
/// the length of the table, its first value and its sum.
fn one_value_forms() -> Vec<(&'static str, Value)> {
    vec![
        ("n=a column", column("n")),
        (
            "n=a cut of one value",
            column_then("n", vec![call("Expr.head", json!({ "n": doc::whole(1) }))]),
        ),
        (
            "n=a column plus one",
            column_then(
                "n",
                vec![call("Expr.add", json!({ "other": doc::whole(1) }))],
            ),
        ),
        (
            "n=the length of the table",
            chain(call("polars.len", json!({})), Vec::new()),
        ),
        (
            "n=the first value",
            column_then("n", vec![call("Expr.first", json!({}))]),
        ),
        (
            "n=the sum",
            column_then("n", vec![call("Expr.sum", json!({}))]),
        ),
        (
            "n=the length of what a column imploded holds",
            column_then(
                "n",
                vec![
                    call("Expr.implode", json!({})),
                    call("Expr.list.len", json!({})),
                ],
            ),
        ),
    ]
}

/// Every size a call is given, as an axis named `name`, each with `with_replacement` not set, false
/// and true; the cells the guard holds back are left out by name.
fn forms(name: &'static str) -> Choices<Given> {
    let mut sizes: Vec<(String, Given)> = vec![("neither".to_owned(), Given::neither())];
    for number in [0, 1, 2, 4] {
        sizes.push((
            format!("n={number}"),
            Given {
                n: Some(small(number)),
                ..Given::neither()
            },
        ));
    }
    sizes.push((
        "n=null".to_owned(),
        Given {
            n: Some(null()),
            ..Given::neither()
        },
    ));
    for number in [0.0, 0.5, 1.0, 1.5, -0.5] {
        sizes.push((
            format!("fraction={number:?}"),
            Given {
                fraction: Some(share(number)),
                ..Given::neither()
            },
        ));
    }
    sizes.push((
        "fraction=null".to_owned(),
        Given {
            fraction: Some(null()),
            ..Given::neither()
        },
    ));
    for (label, n, fraction) in [
        ("both n=1 and fraction=0.5", small(1), share(0.5)),
        ("both n=0 and fraction=0.0", small(0), share(0.0)),
        ("both n=null and fraction=null", null(), null()),
    ] {
        sizes.push((
            label.to_owned(),
            Given {
                n: Some(n),
                fraction: Some(fraction),
                ..Given::neither()
            },
        ));
    }
    for (label, n) in one_value_forms() {
        sizes.push((
            label.to_owned(),
            Given {
                n: Some(n),
                ..Given::neither()
            },
        ));
    }
    let mut axis = Choices::new(name);
    for (label, size) in sizes {
        for replacement in [Flag::NotSet, Flag::Set(false), Flag::Set(true)] {
            let given = Given {
                with_replacement: replacement,
                ..size.clone()
            };
            let label = format!("{label}, with_replacement {}", replacement.words());
            axis = if given.is_held() {
                axis.leave_out(label, doc::SAMPLE_NOT_ASKED)
            } else {
                axis.with(label, given)
            };
        }
    }
    axis.leave_out(
        "with_replacement or shuffle given none or a text",
        "Python refuses it with a TypeError before Polars is asked, as it refuses a flag that is no \
         bool for any method",
    )
    .leave_out(
        "n written as none",
        "a document holds no such argument: a parameter that is not given is not in the call",
    )
}

/// What a cell reads: a column of the world, in a form.
#[derive(Debug, Clone)]
struct Start(Column, Form);

fn receivers() -> Choices<Start> {
    let mut axis = Choices::new("receiver");
    for (label, held) in World::get().columns("receiver").iter() {
        for (form_label, form) in [
            ("a column", Form::Column),
            ("one value", Form::OneValue),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
        ] {
            let name = format!("{label} {form_label}");
            let typed_in = match form {
                Form::Literal => held.class.and_then(literals::one_of).is_some(),
                _ => true,
            };
            axis = if typed_in {
                axis.with(name, Start(held.clone(), form))
            } else {
                axis.leave_out(
                    name,
                    "the editor types in no literal of a list, an array or a struct, nor of a \
                     class whose dtype a document cannot write, or the tables have no class of",
                )
            };
        }
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis.one_of_each(
        Scale::of_run(),
        "form of a column and kind of column: one column of each kind of class or dtype with no class",
        |_, Start(held, form)| format!("{} {form:?}", held.kind()),
    )
}

/// What a cell asks.
#[derive(Debug, Clone)]
enum Asks {
    /// One call after a start, at a place.
    One {
        method: Method,
        start: Start,
        given: Given,
        stand: Stand,
    },
    /// Two values beside one another in a select.
    Pair { first: Given, second: Beside },
}

/// What stands beside a sample in a pair.
#[derive(Debug, Clone)]
enum Beside {
    Sample(i64),
    Cut(i64),
    Column,
}

impl Beside {
    fn expression(&self) -> Value {
        match self {
            Self::Sample(n) => column_then("n", vec![call(SAMPLE, json!({ "n": small(*n) }))]),
            Self::Cut(n) => column_then("n", vec![call("Expr.head", json!({ "n": small(*n) }))]),
            Self::Column => column("n"),
        }
    }
}

/// The expression and the case a cell asks.
fn case_of(asks: &Asks) -> Result<Case, String> {
    match asks {
        Asks::One {
            method,
            start: Start(held, form),
            given: arguments,
            stand,
        } => {
            let (start, mut links) = given(held, *form, *stand, "as the receiver")?;
            links.push(call(method.id, Value::Object(arguments.arguments())));
            let expression = chain(start, links);
            let working = World::get().of(&[held.label.as_str()]);
            match stand {
                Stand::Context(context) => {
                    dageist_polars_fuzz::places::at(*context, expression, working)
                }
                Stand::Window | Stand::WindowThatJoins => {
                    let mut over = json!({ "partition_by": many(vec![column("k")]) });
                    if *stand == Stand::WindowThatJoins {
                        over["mapping_strategy"] = json!({ "choice": "join" });
                    }
                    Case::of_step(
                        "LazyFrame.select",
                        json!({ "exprs": many(vec![then(expression, [call("Expr.over", over)])]) }),
                        working,
                        Connections::new(),
                    )
                }
                Stand::PivotAggregate => Case::of_step(
                    "LazyFrame.pivot",
                    json!({
                        "on": { "columns": ["k"] },
                        "on_columns": { "table": "on_k" },
                        "index": { "columns": ["n"] },
                        "values": { "columns": [held.name] },
                        "aggregate_function": expression,
                    }),
                    working,
                    Connections::new().table(
                        "on_k",
                        polars::prelude::df!("k" => ["a", "b"]).expect("the values"),
                    ),
                ),
            }
        }
        Asks::Pair { first, second } => {
            let held = World::get().column("Int64");
            let sampled = chain(
                column_call(&held.name),
                vec![call(SAMPLE, Value::Object(first.arguments()))],
            );
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![sampled, second.expression()]) }),
                World::get().of(&["Int64"]),
                Connections::new(),
            )
        }
    }
}

fn refused_by_the_rule(refusal: &WalkRefusal) -> bool {
    matches!(refusal.refusal().source(), RefusalSource::Rule(rule) if rule.name() == BOTH)
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Rows)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    method: Option<Method>,
    start: Option<Start>,
    given: Option<Given>,
    stand: Option<Stand>,
    second: Option<Beside>,
    engine: Option<Engine>,
}

impl Point {
    fn asks(&self) -> Result<Asks, String> {
        let given = self.given.clone().ok_or("no call")?;
        if let Some(second) = &self.second {
            return Ok(Asks::Pair {
                first: given,
                second: second.clone(),
            });
        }
        let method = self.method.clone().ok_or("no method")?;
        let start = match &self.start {
            Some(start) => start.clone(),
            None => Start(World::get().column(method.receiver).clone(), Form::Column),
        };
        Ok(Asks::One {
            method,
            start,
            given,
            stand: self.stand.unwrap_or_else(select),
        })
    }
}

/// The judgement of a cell: the walk and Polars each say allow or refuse. A call that gives both
/// `n` and `fraction` is held to the one refusal of the walk that is Python's, by the rule; every
/// other call is held to a refusal that is not by it.
fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let mut question = point.engine.map_or(*question, |engine| question.on(engine));
    let asks = point.asks();
    question.walk_counts = match &asks {
        Ok(Asks::One { given, .. } | Asks::Pair { first: given, .. }) if given.gives_both() => {
            refused_by_the_rule
        }
        _ => |refusal| !refused_by_the_rule(refusal),
    };
    question.judge(asks.and_then(|asks| case_of(&asks)))
}

const SELECT_ONLY_FORMS: &str = "every form of the call is crossed in a select only: the grid of the \
     places crosses seven calls at every place over three forms of a column, and a place does not \
     read what a sample is given differently, except that Polars may not evaluate a call there";

fn forms_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-forms")
        .axis(Stand::select_only(SELECT_ONLY_FORMS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(methods(), |point, method| {
            point.method = Some(method.clone())
        })
        .axis(receivers(), |point, start| {
            point.start = Some(start.clone())
        })
        .axis(forms("given"), |point, given| {
            point.given = Some(given.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

/// Whether the builders of the adapter, where it is built for tests, cannot read the number of a
/// literal typed as `word`: a text that is no number, which Polars refuses to cast to a count, and a
/// number a narrow float turns to infinity. The guard of the harness counts the numbers a document
/// writes and holds none of them, since Polars refuses each before it draws a value; the builders
/// hold a number they cannot read as a size, so no cell with replacement asks one.
fn the_builders_cannot_read(written: &Written, word: Option<&str>) -> bool {
    let number = match written {
        Written::Integer(number) => Some(*number as f64),
        Written::Float(number) => Some(*number),
        Written::Text(text) => text.trim().parse::<f64>().ok(),
        Written::Flag(_) | Written::Null => None,
    };
    match (written, word) {
        (Written::Text(_), None | Some("String")) => number.is_none(),
        (Written::Flag(_), Some("String")) => true,
        (_, Some("Float16")) => number.is_some_and(|number| number.abs() > 65_504.0),
        (_, Some("Float32")) => number.is_some_and(|number| number.abs() > f64::from(f32::MAX)),
        _ => false,
    }
}

/// The numbers typed in as `n` and as `fraction`, with each dtype a literal is given, with and
/// without replacement, as an axis named `size`.
fn numbers() -> Choices<Given> {
    let values = literals::values_of_run(8);
    let words = literals::dtype_words_of_run();
    let mut axis = Choices::new("size");
    for parameter in ["n", "fraction"] {
        for (label, written) in values.iter() {
            for (word_label, word) in words.iter() {
                for replacement in [Flag::NotSet, Flag::Set(true)] {
                    let typed = Some(written.expression(word.as_deref()));
                    let given = Given {
                        n: typed.clone().filter(|_| parameter == "n"),
                        fraction: typed.filter(|_| parameter == "fraction"),
                        with_replacement: replacement,
                        ..Given::neither()
                    };
                    let label = format!(
                        "{parameter}={label} as {word_label}, with_replacement {}",
                        replacement.words()
                    );
                    axis = if given.is_held() {
                        axis.leave_out(label, doc::SAMPLE_NOT_ASKED)
                    } else if replacement == Flag::Set(true)
                        && the_builders_cannot_read(written, word.as_deref())
                    {
                        axis.leave_out(
                            label,
                            "with replacement the builders of the adapter, built for tests, hold a \
                             size they cannot read as a number, which Polars refuses to cast to a \
                             count before it draws a value; the same cell is asked without \
                             replacement",
                        )
                    } else {
                        axis.with(label, given)
                    };
                }
            }
        }
    }
    axis
}

fn numbers_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-numbers")
        .axis(methods(), |point, method| {
            point.method = Some(method.clone())
        })
        .axis(numbers(), |point, given| point.given = Some(given.clone()))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

/// The size of the default and of two values, as an axis named `size`.
fn default_and_two() -> Choices<Option<i64>> {
    Choices::new("size")
        .with("the default", None)
        .with("n=2", Some(2))
}

fn flags_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-flags")
        .axis(methods(), |point, method| point.method = Some(method.clone()))
        .axis(default_and_two(), |point, size| {
            point.given = Some(Given {
                n: size.map(small),
                ..Given::neither()
            });
        })
        .axis(
            Choices::of(
                "shuffle",
                [Flag::NotSet, Flag::Set(true), Flag::Set(false), Flag::Null]
                    .map(|flag| (flag.words(), flag)),
            ),
            |point, flag| {
                if let Some(given) = &mut point.given {
                    given.shuffle = *flag;
                }
            },
        )
        .axis(
            Choices::of(
                "with_replacement",
                [Flag::NotSet, Flag::Set(true)].map(|flag| (flag.words(), flag)),
            )
            .leave_out(
                "false, none and a text",
                "false is not set, which the grid of the forms crosses, and Python refuses none and a \
                 text with a TypeError",
            ),
            |point, flag| {
                if let Some(given) = &mut point.given {
                    given.with_replacement = *flag;
                }
            },
        )
        .axis(
            Choices::of("seed", [("not set", None), ("0", Some(0)), ("1", Some(1))]).leave_out(
                "the edges of a seed",
                "`seeds.rs` crosses the seed of every method that takes one with its edges",
            ),
            |point, seed| {
                if let Some(given) = &mut point.given {
                    given.seed = *seed;
                }
            },
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

/// The calls a place is crossed with, as an axis named `call`.
fn place_calls() -> Choices<Given> {
    let call_of = |n: Option<Value>, fraction: Option<Value>, replacement: Flag| Given {
        n,
        fraction,
        with_replacement: replacement,
        ..Given::neither()
    };
    Choices::new("call")
        .with("sample()", call_of(None, None, Flag::NotSet))
        .with("sample(1)", call_of(Some(small(1)), None, Flag::NotSet))
        .with("sample(2)", call_of(Some(small(2)), None, Flag::NotSet))
        .with(
            "sample(n=the length of the table)",
            call_of(
                Some(chain(call("polars.len", json!({})), Vec::new())),
                None,
                Flag::NotSet,
            ),
        )
        .with(
            "sample(fraction=1.0)",
            call_of(None, Some(share(1.0)), Flag::NotSet),
        )
        .with(
            "sample(fraction=0.5)",
            call_of(None, Some(share(0.5)), Flag::NotSet),
        )
        .with(
            "sample(2, with_replacement=true)",
            call_of(Some(small(2)), None, Flag::Set(true)),
        )
}

fn places_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-places")
        .axis(Stand::axis("place"), |point, stand| {
            point.stand = Some(*stand)
        })
        .axis(methods(), |point, method| {
            point.method = Some(method.clone())
        })
        .axis(
            Choices::of(
                "form",
                [
                    ("a column", Form::Column),
                    ("one value", Form::OneValue),
                    ("the first row", Form::FirstRow),
                ],
            )
            .leave_out(
                "a literal",
                "it gives one value, as the first value of a column does: the grid of the forms \
                 crosses every form in a select",
            ),
            |point, form| {
                let receiver = point
                    .method
                    .as_ref()
                    .map_or("Int64", |method| method.receiver);
                point.start = Some(Start(World::get().column(receiver).clone(), *form));
            },
        )
        .axis(place_calls(), |point, given| {
            point.given = Some(given.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

/// What stands beside a sample, as an axis named `beside`.
fn besides() -> Choices<Beside> {
    let mut axis = Choices::new("beside");
    for n in [1, 2] {
        axis = axis.with(format!("a sample of {n}"), Beside::Sample(n));
    }
    for n in [1, 2, 3] {
        axis = axis.with(format!("a cut of {n}"), Beside::Cut(n));
    }
    axis.with("a column", Beside::Column)
}

fn counts_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-counts")
        .axis(
            Choices::of(
                "sample",
                [("of 1", 1), ("of 2", 2)].map(|(label, n)| {
                    (
                        label,
                        Given {
                            n: Some(small(n)),
                            ..Given::neither()
                        },
                    )
                }),
            ),
            |point, given| point.given = Some(given.clone()),
        )
        .axis(besides(), |point, second| {
            point.second = Some(second.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

fn grid_of(cells: Grid<Point>) -> Verdicts<Outcome> {
    let question = question();
    cells.judge(|point| judged(point, &question))
}

/// The words of the refusal of a sample larger than what it follows, without replacement.
const POPULATION: &str = "cannot take a larger sample than the total population";

/// What the walk says where it refuses a count of values that the data or the arguments decide.
const COUNT_WORDS: [&str; 3] = [
    "rule values-meet-in-count",
    "rule window-input-is-not-counted",
    "which is neither one value nor the table's rows, may not end an expression in",
];

/// What stands in every grid: what the editor cannot type in, a value that does not cast to the
/// dtype it is typed as, a sample without replacement that Polars refuses for what it follows, and
/// a share of a list outside 0 to 1.
fn known_shared() -> Vec<Known<Kind>> {
    let mut known: Vec<Known<Kind>> = known_unbuildable();
    known.extend([
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new(),
            "the value does not cast to the dtype it is given: a whole number past its edges, a \
             text that is no number of it, a float that overflows it. The step engine refuses the \
             step when it builds the literal, as Python's lit does, and the walk allows it, though \
             it could foretell it by casting the value as the catalogue does (#225)",
        )
        .saying_one_of(&["conversion from `", "casting from ", "cannot cast "])
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new(),
            "the table of the schema refuses a conversion of a whole number to the dtype Null, \
             which the null given as the count or the share is, where Polars folds it (#228)",
        )
        .saying("to `null` failed")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new(),
            "without replacement Polars refuses a sample of more values than it follows, which the \
             rows decide, a table of no rows having none to follow, and which the elements of a \
             list decide for the sample of each list; the walk allows it where it does not know \
             what the data hold",
        )
        .saying(POPULATION)
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", LIST_SAMPLE),
            "Polars refuses a share of the values of a list outside 0 to 1 without replacement, \
             whatever the lists hold and on a table of no rows too, where the walk reads no value \
             of a share (#224)",
        )
        .saying("fraction must be between")
        .shared(),
    ]);
    known
}

/// What the walk and Polars say apart where a call is given a number typed in as `n`.
fn known_of_the_typed_counts(axis: &'static str) -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts(axis, "n="),
            "Polars casts the count to a whole number of 32 bits without a sign, strictly, when the \
             rows run, and refuses a number below nothing, one it cannot cast, a text that is no \
             whole number and a value of a date, a moment or a length of time; the walk reads no \
             value of a count (#229)",
        )
        .saying("failed in column 'literal'")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts(axis, "n="),
            "the tables measured the count as a text that is no number, and refuse the numeric text \
             that Polars casts to a count where it takes one (#229)",
        )
        .saying("failed in column 'b'")
        .shared(),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().starts(axis, "n="),
            "Polars casts a number with a fraction to the whole number of a count, cutting its \
             fraction, and the walk does not know the dtype of a float given where a count of \
             whole numbers goes (#229)",
        )
        .saying("the dtype of an argument of")
        .shared(),
    ]
}

/// A number typed in that Polars panics on where it builds its own words for the value it refuses.
fn known_of_the_panics() -> Vec<Known<Kind>> {
    vec![Known::new(
        Kind::PolarsPanicked,
        Pattern::new().contains_one_of("size", ["2147483647.0 as Date"]),
        "Polars panics in the words it makes of a day past the calendar, when it refuses the count \
         or the share typed as a Date: a Polars bug candidate",
    )
    .saying("out-of-range date")]
}

/// What the walk and Polars say apart in the grids that cross numbers.
fn known_of_the_numbers() -> Vec<Known<Kind>> {
    let mut known = known_shared();
    known.extend(known_of_the_typed_counts("size"));
    known.extend(known_of_the_panics());
    known
}

/// What the walk and Polars say apart in the grid of the flags.
fn known_of_the_flags() -> Vec<Known<Kind>> {
    known_shared()
}

/// The cells of another grid where a sample without replacement asks Polars for more values than it
/// follows, which the rows decide, and on a table of no rows the default of one value too; the
/// walk allows the call where it does not know what the data hold. `pattern` names the cells in the
/// grid that holds the sample.
pub(super) fn known_a_sample_the_rows_decide(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "without replacement Polars refuses a sample of more values than it follows, which the \
         rows decide, a table of no rows having none to follow, where the walk allows it as it \
         does not know what the data hold",
    )
    .saying(POPULATION)
    .shared()
}

/// One value that is a column and no scalar, which `sample` reads its count and its share as and
/// Polars refuses where the rows run.
pub(super) fn known_a_sample_given_a_column(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "Polars reads the count and the share of a sample, and the fill of a shift, as a scalar and \
         refuses a column of one value where it plans the call, which the walk reads as one value \
         (#252)",
    )
    .saying_one_of(&["must be a scalar value in `sample`", "must be a scalar value in `shift_and_fill`"])
    .shared()
}

/// A sample of what is one value, a value typed in, the first value of a column or the first row,
/// which Polars refuses without replacement for a count above one whatever the rows are, where the
/// walk knows the count of what the sample follows and allows it, as the pattern `pattern` names
/// the cells.
fn known_of_a_count_the_arguments_fix(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "without replacement Polars refuses a sample of more values than it follows, and where the \
         walk knows the count of what the sample follows, one value typed in, the first value of a \
         column or its first row, it allows a count above it, which no rows change (#461)",
    )
    .saying(POPULATION)
    .shared()
}

/// What the walk and Polars say apart in the grid of the forms.
fn known_of_the_forms() -> Vec<Known<Kind>> {
    let mut known = known_shared();
    known.push(known_of_a_count_the_arguments_fix(
        Pattern::new()
            .is("method", SAMPLE)
            .contains_one_of("receiver", [" one value", " the first row", " a literal"]),
    ));
    known.extend(known_of_the_typed_counts("given"));
    known.extend(known_of_the_walk_counts());
    known.extend([Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().contains_one_of("receiver", ["Binary ", "Categorical ", "Enum "]),
        "the tables have no class for a binary, a categorical or an enum, so the walk does not \
             know what a sample of one follows, where Polars takes the call (#237)",
    )
    .saying_one_of(&[
        "the dtype before Expr.first is not known",
        "the dtype before Expr.head is not known",
        "the dtype before Expr.sample is not known",
    ])]);
    known
}

/// The places of a key that orders a window or the `sort` step, which Polars refuses where the key
/// is one value in the in-memory engine.
const SORT_KEYS: [&str; 5] = [
    "sort",
    "sort > over.order_by",
    "select > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
];

/// What the walk refuses of a count that may be the rows, in every grid that puts a sample beside
/// a column, in a window, as a key or as the input of a window.
fn known_of_the_walk_counts() -> Vec<Known<Kind>> {
    vec![Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new(),
        "a count that may be the rows, as the length of the table and a fraction of 1 are, or a \
         value beside a column, in a window and as a key, is refused by the walk as it refuses any \
         count the data or the arguments decide, where Polars takes it: stricter by design (#232)",
    )
    .saying_one_of(&COUNT_WORDS)
    .shared()]
}

/// What the walk and Polars say apart in the grid of the places.
fn known_of_the_places() -> Vec<Known<Kind>> {
    let mut known = known_shared();
    known.push(known_of_a_count_the_arguments_fix(
        Pattern::new()
            .is("method", SAMPLE)
            .one_of("form", ["one value", "the first row"]),
    ));
    known.extend(known_of_the_walk_counts());
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("place", "pivot aggregate"),
            "Polars lets an aggregate that gives a value for each row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("form", "one value")
                .one_of("place", SORT_KEYS),
            "a sample of one value is one value, which the streaming engine of Polars, and the one \
             it picks, take as a key by repeating it, where the in-memory engine refuses it as a \
             column of one value beside more rows; the walk says one value and allows it (#430)",
        )
        .saying_one_of(&[
            "sort expressions must have same length as DataFrame",
            "the order by expression evaluated to a length",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("place", "group_key"),
            "the values a sample of two makes are fewer than the rows of the table, which the \
             in-memory engine of Polars refuses as the key of a group of the table's rows; the walk \
             allows the count the data decide there (#430)",
        )
        .saying("can't broadcast Series"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("form", "one value")
                .one_of("place", ["aggregate", "aggregate > condition.value"]),
            "after `first()` Polars gives a list of the sample for each group in an aggregate, where \
             the walk gives one value (#244)",
        )
        .saying("Polars gives List(Int"),
    ]);
    known
}

/// What the walk and Polars say apart in the grid of the counts.
fn known_of_the_counts() -> Vec<Known<Kind>> {
    let mut known = known_shared();
    known.extend([Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().starts("beside", "a cut of"),
        "a cut of two or three values of the table's three rows is more than the one or two values \
         of a sample beside it, which the walk, reading a cut as at most as many values as it is \
         given, may meet: the rows decide",
    )
    .saying_one_of(&[
        "lengths don't match",
        "zip node received non-equal length inputs",
    ])]);
    known
}

#[test]
fn every_form_of_a_sample_is_what_python_and_polars_say() {
    grid_of(forms_cells()).assert_agree(&known_of_the_forms(), 48_732);
}

#[test]
fn a_number_typed_as_a_size_is_what_python_and_polars_say() {
    grid_of(numbers_cells()).assert_agree(&known_of_the_numbers(), 3_129);
}

#[test]
fn the_flags_and_the_seed_of_a_sample_are_what_python_and_polars_say() {
    grid_of(flags_cells()).assert_agree(&known_of_the_flags(), 288);
}

#[test]
fn a_sample_is_what_polars_says_in_every_place() {
    grid_of(places_cells()).assert_agree(&known_of_the_places(), 4_788);
}

#[test]
fn the_count_of_a_sample_is_what_polars_says_beside_a_column_a_cut_and_another_sample() {
    grid_of(counts_cells()).assert_agree(&known_of_the_counts(), 36);
}

#[test]
fn the_entries_and_the_rule_of_the_grids_are_in_the_catalogue() {
    for id in [SAMPLE, LIST_SAMPLE] {
        assert!(
            dageist_catalog::entry(id).is_some(),
            "{id} is no entry of the catalogue"
        );
    }
    assert!(
        Rule::ALL.iter().any(|rule| rule.name() == BOTH),
        "{BOTH} is the name of no rule"
    );
}

/// The case of every cell of `cells`, which is built and never asked.
fn every_case_of(cells: &Grid<Point>) -> Vec<(String, Result<Case, String>)> {
    (0..cells.size())
        .map(|index| {
            let label = format!("{:?}", cells.labels(index));
            let case = cells.point(index).asks().and_then(|asks| case_of(&asks));
            (label, case)
        })
        .collect()
}

#[test]
fn no_cell_of_the_grids_of_the_samples_is_held_back() {
    for cells in [
        forms_cells(),
        numbers_cells(),
        flags_cells(),
        places_cells(),
        counts_cells(),
    ] {
        let name = cells.name();
        let held: Vec<String> = every_case_of(&cells)
            .into_iter()
            .filter(|(_, case)| {
                case.as_ref().err().map(String::as_str) == Some(doc::SAMPLE_NOT_ASKED)
            })
            .map(|(label, _)| label)
            .collect();
        assert!(
            held.is_empty(),
            "{name}: {} cells are held back, as {:?}",
            held.len(),
            held.first()
        );
    }
}

/// A case that is only built, never asked, of a sample with replacement past what is asked: the
/// numbers here are the ones no run asks, and each is held where it stands.
#[test]
fn a_sample_past_what_is_asked_is_no_cell() {
    let rows = World::get().of(&["Int64"]);
    let sum = column_then("n", vec![call("Expr.sum", json!({}))]);
    for (entry, arguments) in [
        (SAMPLE, json!({ "n": small(4_294_967_295) })),
        (SAMPLE, json!({ "n": small(i64::MAX) })),
        (SAMPLE, json!({ "fraction": share(1e300) })),
        (SAMPLE, json!({ "fraction": share(f64::MAX) })),
        (SAMPLE, json!({ "n": sum.clone() })),
        (LIST_SAMPLE, json!({ "n": small(4_294_967_295) })),
        (LIST_SAMPLE, json!({ "fraction": share(1e300) })),
        (LIST_SAMPLE, json!({ "n": sum.clone() })),
        (SAMPLE, json!({ "n": small(1_001) })),
        (SAMPLE, json!({ "fraction": share(3.5) })),
    ] {
        let mut arguments = arguments;
        arguments["with_replacement"] = doc::flag(true);
        let made = Case::of_step(entry, arguments.clone(), rows.clone(), Connections::new());
        assert_eq!(
            made.err().as_deref(),
            Some(doc::SAMPLE_NOT_ASKED),
            "{entry} {arguments}"
        );
    }
    // Three samples with replacement in one document are held too.
    let three = chain(
        column_call("n"),
        (0..3)
            .map(|_| {
                call(
                    SAMPLE,
                    json!({ "n": small(1), "with_replacement": doc::flag(true) }),
                )
            })
            .collect(),
    );
    let made = Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![three]) }),
        rows,
        Connections::new(),
    );
    assert_eq!(made.err().as_deref(), Some(doc::SAMPLE_NOT_ASKED));
}
