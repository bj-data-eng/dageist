//! The grid of this file holds to Python and Polars the seed of each method of the catalogue that
//! takes one. It checks that the walk and Polars, asked through its Python API, both allow or both
//! refuse the step of each cell.
//!
//! Python passes the seed of `hash`, `rank`, `rolling_rank`, `rolling_rank_by`, `sample`,
//! `list.sample` and `shuffle` to Polars as a `UInt64`, and refuses a negative seed, a seed out of
//! the range of `UInt64`, a float and a string with an error of its own before Polars is asked,
//! whatever the receiver, the method of a rank, the table and the engine.
//! The methods are the catalogue's entries that have a parameter named `seed`, so a method that
//! takes a seed and is catalogued later is crossed by the grid as it is built.
//!
//! What the grid crosses:
//!
//! - the method, as each call it makes: its entry, and for a rank the method of the rank beside it,
//!   `random`, which draws by the seed, and the one left to its default, which does not;
//! - the seed: not set; the integers a quick run keeps one of each group of, which are each sign
//!   and the smallest integer class that holds them; the edges of the integers a document holds,
//!   each side of zero and of the largest `Int64`; and, as what the editor does not build, a float
//!   and a string;
//! - the receiver each method takes as its own: a column of strings, of integers and of floats;
//! - each engine Polars executes a query with: the one it picks, the in-memory one and the
//!   streaming one, on a table of three rows and, beside it, on a table of zero rows, as the tables
//!   count a combination.
//!
//! A cell is agreed on where the walk and Polars both allow it with the dtype Polars gives, the
//! full name of it where both allow the call in a select, or both refuse it, and the dtype of
//! schema resolution is compared even where the execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - a seed above the largest `Int64`, which a document cannot write;
//! - a seed written as a Boolean or a null: a document holds a Boolean for a parameter that takes a
//!   Boolean, and a seed left to its default is the cell `not set`;
//! - a seed literal with an explicit dtype: a seed is an integer of the document, which takes no
//!   dtype;
//! - the contexts, the forms of the receiver and the other receivers: a context does not read a
//!   seed differently, except that Polars may not evaluate a call in a context, and the grids of
//!   every context and of every class cross each method with its seed left to its default.

use dageist_catalog::Entry;
use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, expression_from};
use dageist_polars_fuzz::judge::{Case, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::Engine;
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, given, known_unbuildable};
use super::samples::known_a_sample_the_rows_decide;
use super::value_methods::{dtype_polars_gives, integers, own_receiver};

/// The seeds a bound lies between: each side of zero, and the edges of `Int64`.
const SEED_EDGES: [i64; 6] = [i64::MIN, -1, 0, 1, i64::MAX - 1, i64::MAX];

/// A seed a cell gives: not set, or a value a document writes.
#[derive(Debug, Clone, PartialEq)]
enum Seed {
    /// The parameter is left to its default.
    NotSet,
    /// A value of the document.
    Given(Written),
}

/// The seeds the methods are given: not set, the integers a quick run keeps one of each group of,
/// the edges of a seed, and the floats and the strings at the run's scale, which a document holds
/// no seed as.
fn seeds() -> Choices<Seed> {
    let mut axis = Choices::new("seed").with("not set", Seed::NotSet);
    let mut kept: Vec<Written> = Vec::new();
    for (label, written) in integers().iter() {
        kept.push(written.clone());
        axis = axis.with(label.to_owned(), Seed::Given(written.clone()));
    }
    for number in SEED_EDGES {
        let written = Written::Integer(number);
        if !kept.contains(&written) {
            axis = axis.with(written.label(), Seed::Given(written));
        }
    }
    // A document writes a seed as an integer, so what the editor does not build is one of a group
    // it reads alike: a quick run keeps a float with a fractional part and an integral float of
    // each sign, and a string that parses into a float and one that does not.
    let floats = literals::edge_floats().one_of_each(
        Scale::of_run(),
        "sign of a float and whether it is integral",
        |_, written| match written {
            Written::Float(number) => (number.is_sign_negative(), number.fract() == 0.0),
            _ => (false, false),
        },
    );
    for (label, written) in floats.iter() {
        axis = axis.with(label.to_owned(), Seed::Given(written.clone()));
    }
    let strings = literals::edge_strings().one_of_each(
        Scale::of_run(),
        "a string that parses into a float and a string that does not",
        |_, written| match written {
            Written::String(string) => string.trim().parse::<f64>().is_ok(),
            _ => false,
        },
    );
    for (label, written) in strings.iter() {
        axis = axis.with(label.to_owned(), Seed::Given(written.clone()));
    }
    axis.leave_out(
        "9223372036854775808 to 18446744073709551615",
        "Python and Polars take a seed up to the largest UInt64, and a document holds an Int64, so \
         a seed above its largest cannot be written",
    )
    .leave_out(
        "a Boolean and a null",
        "a document holds a Boolean for a parameter that takes a Boolean, and a seed left to its \
         default is the cell `not set`",
    )
    .leave_out(
        "an integer given a dtype",
        "a seed is an integer of the document, which takes no dtype",
    )
}

/// The labels of the seeds that are a float of any value or a string.
fn seeds_that_are_no_integer() -> Vec<String> {
    seeds()
        .iter()
        .filter(|(_, seed)| {
            matches!(
                seed,
                Seed::Given(
                    Written::Float(_) | Written::String(_) | Written::Boolean(_) | Written::Null
                )
            )
        })
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// A call of a method that takes a seed: the entry, the method of the rank where it has one, and
/// the arguments its other needed parameters are given.
#[derive(Debug, Clone)]
struct Method {
    entry: &'static Entry,
    /// The word of `method` a rank is given, where the call sets it.
    ranking: Option<&'static str>,
}

impl Method {
    fn id(&self) -> &'static str {
        self.entry.id().as_str()
    }

    /// Whether the window is a duration of a key, as the methods of `_by` read it.
    fn is_by(&self) -> bool {
        self.id().ends_with("_by")
    }

    /// Whether the method has a window of values.
    fn has_a_window(&self) -> bool {
        self.entry
            .parameters()
            .iter()
            .any(|parameter| parameter.name() == "window_size")
    }
}

/// Every entry of the catalogue that has a parameter named `seed`, in the order of the catalogue.
fn entries_with_a_seed() -> Vec<&'static Entry> {
    dageist_catalog::entries()
        .iter()
        .filter(|entry| {
            entry
                .parameters()
                .iter()
                .any(|parameter| parameter.name() == "seed")
        })
        .collect()
}

/// The words of `method` a rank is given that draw by the seed, and the one left to its default.
fn ranking_words(entry: &Entry) -> Vec<Option<&'static str>> {
    let Some(parameter) = entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == "method")
    else {
        return vec![None];
    };
    match parameter.kind() {
        dageist_catalog::Kind::Choice(words) if words.contains(&"random") => {
            vec![None, Some("random")]
        }
        _ => vec![None],
    }
}

/// The calls of every method that takes a seed, as an axis named `name`.
fn methods(name: &'static str) -> Choices<Method> {
    let mut axis = Choices::new(name);
    for entry in entries_with_a_seed() {
        for ranking in ranking_words(entry) {
            let method = Method { entry, ranking };
            let label = match ranking {
                Some(word) => format!("{} method {word}", method.id()),
                None => method.id().to_owned(),
            };
            axis = axis.with(label, method);
        }
    }
    axis
}

/// The engines a query is executed in: the one Polars picks for the query, and each of the two.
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

/// What a cell asks: one call of a method with a seed, on a column.
#[derive(Debug, Clone)]
struct Spec {
    method: Method,
    seed: Seed,
    receiver: Column,
}

impl Spec {
    /// The column the call follows: the one the cell gives, and for the sample of each sub-list a
    /// column of lists, since a column of any other class is refused whatever the seed is, and
    /// the rule of the seed is held on a receiver the method takes.
    fn receiver(&self) -> &Column {
        if self.method.id() == "Expr.list.sample" {
            World::get().column("List(Int64)")
        } else {
            &self.receiver
        }
    }
}

/// The key of a method of `_by`: a column of integers, which a window of rows counts.
fn key() -> &'static Column {
    World::get().column("Int64")
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (root, mut methods) = given(
        spec.receiver(),
        Form::Column,
        ExpressionContext::Context(Context::step(Outer::Select)),
        "as the receiver",
    )?;
    let mut arguments = Map::new();
    if let Some(word) = spec.method.ranking {
        arguments.insert("method".to_owned(), doc::choice(word));
    }
    if spec.method.has_a_window() && !spec.method.is_by() {
        arguments.insert("window_size".to_owned(), json!({ "integer": 2 }));
    }
    if spec.method.is_by() {
        let (key_start, key_methods) = given(
            key(),
            Form::Column,
            ExpressionContext::Context(Context::step(Outer::Select)),
            "as the key",
        )?;
        arguments.insert("by".to_owned(), expression_from(key_start, key_methods));
        arguments.insert("window_size".to_owned(), json!({ "duration": "2i" }));
    }
    if let Seed::Given(written) = &spec.seed {
        arguments.insert("seed".to_owned(), written.json());
    }
    methods.push(call(spec.method.id(), Value::Object(arguments)));
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in a select, on a table of the receiver and the key.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver().label.as_str()];
    if spec.method.is_by() && spec.receiver().label != key().label {
        labels.push(key().label.as_str());
    }
    contexts::at(Context::step(Outer::Select), held, World::get().of(&labels))
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// One cell of the grid.
#[derive(Default)]
struct Point {
    method: Option<Method>,
    seed: Option<Seed>,
    receiver: Option<Column>,
    engine: Option<Engine>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            method: self.method.clone().ok_or("no method")?,
            seed: self.seed.clone().ok_or("no seed")?,
            receiver: self.receiver.clone().ok_or("no receiver")?,
        })
    }
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let case = point.spec().and_then(|spec| case_of(&spec));
    let held_to_polars = case.as_ref().ok().map(dtype_polars_gives);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

/// Why the grid stands in a select only.
const SELECT_ONLY_SEEDS: &str = "a seed is crossed in a select only: a context does not read a \
     seed differently, except that Polars may not evaluate a call in a context, and the refusals \
     of a seed are Python's, in every context; the grids of every context cross each method with \
     its seed left to its default";

/// The grid of the seed of every method that takes one, beside each method of a rank, a receiver
/// each takes and each engine.
fn seeds_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("seeds-of-the-catalogue")
        .axis(ExpressionContext::select_only(SELECT_ONLY_SEEDS), |_, _| {})
        .axis(methods("method"), |point, method| {
            point.method = Some(method.clone());
        })
        .axis(seeds(), |point, seed| point.seed = Some(seed.clone()))
        .axis(own_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// What the walk and Polars say apart, and what the document cannot write.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(
        [Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("seed", seeds_that_are_no_integer()),
            "the seed is an integer in the document, so a float or a string is no seed it can \
             write; Python refuses a float and a string as a seed with a TypeError",
        )
        .saying("`seed` takes an integer")]
        .map(Known::shared),
    );
    known.push(known_a_sample_the_rows_decide(
        Pattern::new().is("method", "Expr.sample"),
    ));
    known
}

#[test]
fn every_seed_of_the_catalogue_is_what_python_and_polars_say() {
    seeds_grid().assert_agree(&known(), 1_152);
}

#[test]
fn the_methods_that_take_a_seed_are_the_seven_of_the_catalogue() {
    let ids: Vec<&str> = entries_with_a_seed()
        .iter()
        .map(|entry| entry.id().as_str())
        .collect();
    for wanted in [
        "Expr.hash",
        "Expr.rank",
        "Expr.rolling_rank",
        "Expr.rolling_rank_by",
        "Expr.sample",
        "Expr.list.sample",
        "Expr.shuffle",
    ] {
        assert!(
            ids.contains(&wanted),
            "{wanted} takes a seed and is no entry that has one: {ids:?}"
        );
    }
}
