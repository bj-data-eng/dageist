//! The seed of every method of the catalogue that takes one, held to Python and Polars over a grid,
//! both ways.
//!
//! Python passes the seed of `hash`, `rank`, `rolling_rank`, `rolling_rank_by`, `sample`, `list.sample`
//! and `shuffle` to
//! Polars as an unsigned whole number of 64 bits, and refuses a seed below nothing, a seed past the
//! largest unsigned whole number, a number with a fraction and a text with an error of its own
//! before Polars is asked, whatever the receiver, the method of a rank, the table and the engine.
//! The methods are the catalogue's entries that have a parameter named `seed`, so a method that
//! takes a seed and is catalogued later is crossed by the grid as it is built.
//!
//! What the grid crosses:
//!
//! - the method, as each call it makes: its entry, and for a rank the method of the rank beside
//!   it, `random`, which draws by the seed, and the one left to its default, which does not;
//! - the seed: not set; the whole numbers a quick run keeps one of each kind of, which are each
//!   sign and the smallest class of whole numbers that holds them; the edges of the numbers a
//!   document holds, each side of nothing and of the largest whole number of 64 bits with a sign;
//!   and, as what the editor does not build, a number with a fraction and a text;
//! - the receiver each method takes as its own: a column of text, of a whole number and of a float;
//! - each engine Polars runs the rows with: the one it picks, the in-memory one and the streaming
//!   one, on a table of three rows and, beside it, on a table of none, as the tables count a
//!   combination.
//!
//! A cell is agreed on where the walk and Polars both allow it with the dtype Polars gives, the
//! full name of it where both allow the call in a select, or both refuse it, and the dtype of the
//! schema is compared even where the rows then fail.
//!
//! What the axes leave out, and why:
//!
//! - a seed above the largest whole number of 64 bits with a sign, which a document cannot write;
//! - a seed written as a flag or a null: a document holds a flag for a parameter that takes a
//!   flag, and a seed left to its default is the cell `not set`;
//! - a seed typed in with a dtype: a seed is a whole number of the document, which takes none;
//! - the places, the forms of the receiver and the other receivers: a place does not read a seed
//!   differently, except that Polars may not evaluate a call at a place, and the grids of every
//!   place and of every class cross each method with its seed left to its default.

use dageist_catalog::Entry;
use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::doc::{self, call, chain};
use dageist_polars_fuzz::judge::{Case, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::places;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::Engine;
use serde_json::{Map, Value, json};

use super::rolling::{Form, Stand, given, known_unbuildable};
use super::samples::known_a_sample_the_rows_decide;
use super::value_methods::{dtype_polars_gives, own_receiver, whole_numbers};

/// The seeds a bound lies between: each side of nothing, and the edges of the whole numbers of 64
/// bits with a sign.
const SEED_EDGES: [i64; 6] = [i64::MIN, -1, 0, 1, i64::MAX - 1, i64::MAX];

/// A seed a cell gives: none, or a value a document writes.
#[derive(Debug, Clone, PartialEq)]
enum Seed {
    /// The parameter is left to its default.
    NotSet,
    /// A value of the document.
    Given(Written),
}

/// The seeds the methods are given: not set, the whole numbers a quick run keeps one of each kind
/// of, the edges of a seed, and the numbers with a fraction and the texts at the run's scale,
/// which a document holds no seed as.
fn seeds() -> Choices<Seed> {
    let mut axis = Choices::new("seed").with("not set", Seed::NotSet);
    let mut kept: Vec<Written> = Vec::new();
    for (label, written) in whole_numbers().iter() {
        kept.push(written.clone());
        axis = axis.with(label.to_owned(), Seed::Given(written.clone()));
    }
    for number in SEED_EDGES {
        let written = Written::Integer(number);
        if !kept.contains(&written) {
            axis = axis.with(written.label(), Seed::Given(written));
        }
    }
    // A document writes a seed as a whole number, so what the editor does not build is one of a
    // kind it reads alike: a quick run keeps a number with a fraction and a whole float of each
    // sign, and a text that is a number and one that is none.
    let floats = literals::edge_floats().one_of_each(
        Scale::of_run(),
        "sign of a number with a fraction and whether it is whole",
        |_, written| match written {
            Written::Float(number) => (number.is_sign_negative(), number.fract() == 0.0),
            _ => (false, false),
        },
    );
    for (label, written) in floats.iter() {
        axis = axis.with(label.to_owned(), Seed::Given(written.clone()));
    }
    let texts = literals::edge_texts().one_of_each(
        Scale::of_run(),
        "text that is a number and text that is none",
        |_, written| match written {
            Written::Text(text) => text.trim().parse::<f64>().is_ok(),
            _ => false,
        },
    );
    for (label, written) in texts.iter() {
        axis = axis.with(label.to_owned(), Seed::Given(written.clone()));
    }
    axis.leave_out(
        "9223372036854775808 to 18446744073709551615",
        "Python and Polars take a seed up to the largest unsigned whole number of 64 bits, and a \
         document holds a whole number of 64 bits with a sign, so a seed above its largest cannot \
         be written",
    )
    .leave_out(
        "a flag and a null",
        "a document holds a flag for a parameter that takes a flag, and a seed left to its \
         default is the cell `not set`",
    )
    .leave_out(
        "a whole number given a dtype",
        "a seed is a whole number of the document, which takes no dtype",
    )
}

/// The labels of the seeds that are a float of any value or a text.
fn seeds_that_are_no_whole_number() -> Vec<String> {
    seeds()
        .iter()
        .filter(|(_, seed)| {
            matches!(
                seed,
                Seed::Given(
                    Written::Float(_) | Written::Text(_) | Written::Flag(_) | Written::Null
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

/// The engines the rows are run in: the one Polars picks for the plan, and each of the two.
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
    /// The column the call follows: the one the cell gives, and for the sample of each list a column
    /// of lists, since a column of any other class is refused whatever the seed is, and the rule of
    /// the seed is held on a receiver the method takes.
    fn receiver(&self) -> &Column {
        if self.method.id() == "Expr.list.sample" {
            World::get().column("List(Int64)")
        } else {
            &self.receiver
        }
    }
}

/// The key of a method of `_by`: a column of whole numbers, which a window of rows counts.
fn key() -> &'static Column {
    World::get().column("Int64")
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (start, mut links) = given(
        spec.receiver(),
        Form::Column,
        Stand::Context(Context::step(Outer::Select)),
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
        let (key_start, key_links) = given(
            key(),
            Form::Column,
            Stand::Context(Context::step(Outer::Select)),
            "as the key",
        )?;
        arguments.insert("by".to_owned(), chain(key_start, key_links));
        arguments.insert("window_size".to_owned(), json!({ "duration": "2i" }));
    }
    if let Seed::Given(written) = &spec.seed {
        arguments.insert("seed".to_owned(), written.json());
    }
    links.push(call(spec.method.id(), Value::Object(arguments)));
    Ok(chain(start, links))
}

/// The case of the cell: the expression in a select, on a table of the receiver and the key.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver().label.as_str()];
    if spec.method.is_by() && spec.receiver().label != key().label {
        labels.push(key().label.as_str());
    }
    places::at(Context::step(Outer::Select), held, World::get().of(&labels))
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Rows)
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
const SELECT_ONLY_SEEDS: &str = "a seed is crossed in a select only: a place does not read a seed \
     differently, except that Polars may not evaluate a call at a place, and the refusals of a seed \
     are Python's, whatever the place; the grids of every place cross each method with its seed \
     left to its default";

/// The grid of the seed of every method that takes one, beside each method of a rank, a receiver
/// each takes and each engine.
fn seeds_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("seeds-of-the-catalogue")
        .axis(Stand::select_only(SELECT_ONLY_SEEDS), |_, _| {})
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
            Pattern::new().one_of("seed", seeds_that_are_no_whole_number()),
            "the seed is a whole number in the document, so a float or a text is no \
                 seed it can write; Python refuses a float and a text as a seed \
                 with a TypeError",
        )
        .saying("`seed` takes a whole number")]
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
