//! Ten methods of text and numbers that give a value of their own, held to Polars over grids, both
//! ways.
//!
//! The methods are `Expr.str.normalize`, `encode`, `from_code_point` and `json_path_match`, which
//! give text, `Expr.log10` and `x_log_y`, which give a float, `truncdiv`, which divides and rounds
//! toward zero, `peak_max` and `peak_min`, which say where a value is a peak, and `hash`, which
//! gives a whole number of 64 bits.
//!
//! Python refuses what it checks before Polars is asked: a `form` of `normalize` that is none of
//! `NFC`, `NFKC`, `NFD` and `NFKD`, an `encoding` of `encode` that is neither `hex` nor `base64`,
//! and a `seed` of `hash` that is no unsigned whole number of 64 bits, with a word or a number of
//! the wrong kind. Polars refuses, whatever the values, a JSON path that its parser does not read.
//! What the rows decide, text that is no JSON, a number that is no code point of Unicode and a
//! division by zero, is for a `Known` line.
//!
//! What the grids cross:
//!
//! - the receiver of each method: a column of every class and dtype of the world, lists, arrays
//!   and structs included, and how it is given: the column, one value of it, its first row and a
//!   literal of the class;
//! - every place an expression stands: those of the tables, a window that does not join and one
//!   that does, and a pivot's aggregate;
//! - the word of `form` and of `encoding`: each the call takes and the words Python refuses;
//! - the JSON path: the paths Polars reads, the paths it refuses whatever the values, and the
//!   framework's edge texts, with the rows that hold JSON and the rows that hold none;
//! - what `y` of `x_log_y` and `other` of `truncdiv` are: a column of every class in each form, a
//!   typed null of the class, a number typed in at the edges of the whole numbers and of the
//!   numbers with a fraction given each dtype or none, and a null given each dtype or none, beside a
//!   receiver of every class and a number typed without a dtype;
//! - the `base` of `x_log_y` and the `seed` of `hash` at the framework's edges, with each side of
//!   the bounds Polars or Python holds them to kept at a quick run;
//! - each setting that is a flag, a choice or a number, one at a time.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of none, as the tables
//! count a combination. A cell is agreed on where the walk and Polars both allow it with the dtype
//! Polars gives, the full name of it where both allow the call in a select, or both refuse it, and
//! the dtype of the schema is compared even where the rows then fail.
//!
//! What the axes leave out, and why:
//!
//! - a seed above the largest whole number of 64 bits with a sign is left out of the seeds, which a
//!   document cannot write, and a whole number that a float of 64 bits does not hold exactly is left
//!   out of the bases, which a document writes as the nearest float;
//! - the words, the paths, the operands, the bases and the seeds are crossed with the receiver that
//!   the method takes, and with the forms that read it, only where the cell varies them: the grid
//!   of the receivers crosses every class and every form;
//! - they are crossed in a select only: a place does not read an argument differently, and the
//!   grid of every place crosses each method with the arguments it is given where a cell varies
//!   nothing.

use dageist_catalog::Entry;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{self, call, chain, column, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::places;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{NamedFrom, Series, df};
use serde_json::{Map, Value, json};

use super::rolling::{Form, KEYS, NO_CLASS, Stand, given, known_unbuildable, select};

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Normalize,
    Encode,
    FromCodePoint,
    JsonPathMatch,
    Log10,
    XLogY,
    Truncdiv,
    PeakMax,
    PeakMin,
    Hash,
}

impl Which {
    const ALL: [Self; 10] = [
        Self::Normalize,
        Self::Encode,
        Self::FromCodePoint,
        Self::JsonPathMatch,
        Self::Log10,
        Self::XLogY,
        Self::Truncdiv,
        Self::PeakMax,
        Self::PeakMin,
        Self::Hash,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Normalize => "Expr.str.normalize",
            Self::Encode => "Expr.str.encode",
            Self::FromCodePoint => "Expr.str.from_code_point",
            Self::JsonPathMatch => "Expr.str.json_path_match",
            Self::Log10 => "Expr.log10",
            Self::XLogY => "Expr.x_log_y",
            Self::Truncdiv => "Expr.truncdiv",
            Self::PeakMax => "Expr.peak_max",
            Self::PeakMin => "Expr.peak_min",
            Self::Hash => "Expr.hash",
        }
    }

    /// The entry of the catalogue, where it holds it.
    fn entry(self) -> Option<&'static Entry> {
        dageist_catalog::entry(self.id())
    }

    /// The name of the parameter that is another expression, where the method has one.
    const fn operand(self) -> Option<&'static str> {
        match self {
            Self::XLogY => Some("y"),
            Self::Truncdiv => Some("other"),
            _ => None,
        }
    }

    /// The arguments a call is given where a cell varies nothing: what the method needs, and its
    /// other parameters left to their defaults.
    fn base(self) -> Map<String, Value> {
        let mut arguments = Map::new();
        match self {
            Self::Encode => {
                arguments.insert("encoding".to_owned(), doc::choice("hex"));
            }
            Self::JsonPathMatch => {
                arguments.insert("json_path".to_owned(), doc::string("$.a"));
            }
            _ => {}
        }
        arguments
    }

    /// Whether the rows of the column of text are JSON, which the method reads.
    const fn reads_json(self) -> bool {
        matches!(self, Self::JsonPathMatch)
    }
}

/// Every method as an axis named `name`, with `keep` of them.
fn methods(name: &'static str, keep: impl Fn(Which) -> bool) -> Choices<Which> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = if keep(which) {
            axis.with(which.id(), which)
        } else {
            axis.leave_out(
                which.id(),
                "the grid crosses what the method reads; the other grids of the file hold the rest",
            )
        };
    }
    axis
}

/// What the other expression of a method that has one is.
#[derive(Debug, Clone)]
pub(super) enum Operand {
    /// A column of the world, and how it is given.
    Column(Column, Form),
    /// A value typed in, and the dtype it is given where it has one.
    Literal(Written, Option<String>),
}

/// How the other expression is given where a cell varies nothing: a number typed in as the dtype of
/// a whole number of 64 bits.
fn base_operand() -> Operand {
    Operand::Literal(Written::Integer(2), Some("Int64".to_owned()))
}

/// The forms of a column as an operand: the four forms of a column, and a null of the dtype of its
/// class.
pub(super) fn operand_forms() -> Choices<Form> {
    Choices::of(
        "form",
        [
            ("a column", Form::Column),
            ("one value", Form::OneValue),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
            ("a typed null", Form::TypedNull),
        ],
    )
}

/// The whole numbers a call is given beside another value, at a quick run one of each kind the code
/// tells apart: the sign of the number, and the smallest class of whole numbers that holds it, so
/// that zero, each side of each class's edges and each sign are kept.
pub(super) fn whole_numbers() -> Choices<Written> {
    literals::edge_integers().one_of_each(
        Scale::of_run(),
        "the sign of the number and the smallest class of whole numbers that holds it",
        |_, written| match written {
            Written::Integer(number) => format!("{:?}", literals::kind_of_whole_number(*number)),
            other => other.label(),
        },
    )
}

/// Every operand as an axis named `name`: a column of every class in each form, a number typed in
/// at the edges of the whole numbers and the numbers with a fraction given each dtype or none, and
/// a null given each dtype or none.
pub(super) fn operands(name: &'static str) -> Choices<Operand> {
    let mut axis = Choices::new(name);
    for (label, column) in World::get().columns_of_run("operand").iter() {
        for (form_label, form) in operand_forms().iter() {
            axis = axis.with(
                format!("{label} {form_label}"),
                Operand::Column(column.clone(), *form),
            );
        }
    }
    for (label, written) in whole_numbers()
        .iter()
        .chain(literals::of_run(literals::edge_floats(), 8).iter())
    {
        for (word_label, word) in literals::dtype_words_of_run().iter() {
            axis = axis.with(
                format!("{label} as {word_label}"),
                Operand::Literal(written.clone(), word.clone()),
            );
        }
    }
    for (word_label, word) in literals::dtype_words_of_run().iter() {
        axis = axis.with(
            format!("null as {word_label}"),
            Operand::Literal(Written::Null, word.clone()),
        );
    }
    axis
}

/// What a cell asks: one call of a method, at a place, on a column.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    arguments: Map<String, Value>,
    /// The text the column of text holds, where the cell sets it.
    sample: Option<Vec<Option<String>>>,
    receiver: Column,
    form: Form,
    /// The other expression, where the method has one.
    operand: Option<Operand>,
    stand: Stand,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (start, mut links) = given(&spec.receiver, spec.form, spec.stand, "as the receiver")?;
    let mut arguments = spec.arguments.clone();
    if let (Some(name), Some(operand)) = (spec.which.operand(), &spec.operand) {
        let held = match operand {
            Operand::Column(column, form) => {
                let (start, links) = given(column, *form, spec.stand, "as the operand")?;
                chain(start, links)
            }
            Operand::Literal(written, word) => written.expression(word.as_deref()),
        };
        arguments.insert(name.to_owned(), held);
    }
    links.push(call(spec.which.id(), Value::Object(arguments)));
    Ok(chain(start, links))
}

/// The case of the cell: the expression at its place, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver.label.as_str()];
    if let Some(Operand::Column(operand, _)) = &spec.operand {
        labels.push(operand.label.as_str());
    }
    let mut working = World::get().of(&labels);
    if let (Some(text), Some(dageist_catalog::allowed::Representative::String)) =
        (&spec.sample, spec.receiver.class)
    {
        let values: Vec<Option<&str>> = text.iter().map(Option::as_deref).collect();
        working
            .with_column(Series::new(spec.receiver.name.as_str().into(), values).into())
            .map_err(|error| format!("the text cannot be set: {error}"))?;
    }
    match spec.stand {
        Stand::Context(context) => places::at(context, held, working),
        Stand::Window | Stand::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.stand == Stand::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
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
                "values": { "columns": [spec.receiver.name] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Rows)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The column of the class a method takes as its own, as the one receiver of the grids that cross
/// an argument.
pub(super) fn own_receiver() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for label in ["String", "Int64", "Float64"] {
        axis = axis.with(label, World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the grid crosses an argument with the class the method takes, and with the one of a whole \
         number and of text that is none: the grid of the receivers crosses every class",
    )
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    which: Option<Which>,
    arguments: Map<String, Value>,
    sample: Option<Vec<Option<String>>>,
    receiver: Option<Column>,
    form: Option<Form>,
    operand: Option<Operand>,
    stand: Option<Stand>,
}

/// Text that holds JSON, which `json_path_match` reads, and a null row.
fn json_rows() -> Vec<Option<String>> {
    vec![
        Some(r#"{"a":1}"#.to_owned()),
        None,
        Some(r#"{"a":{"b":[1,2]}}"#.to_owned()),
    ]
}

/// Text that holds no JSON.
fn not_json_rows() -> Vec<Option<String>> {
    vec![Some("abc".to_owned()), None, Some("{".to_owned())]
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no method")?,
            arguments: self.arguments.clone(),
            sample: self.sample.clone(),
            receiver: self.receiver.clone().ok_or("no receiver")?,
            form: self.form.ok_or("no form")?,
            operand: self.operand.clone(),
            stand: self.stand.unwrap_or_else(select),
        })
    }

    /// The method is the one given, with the arguments it is given where a cell varies nothing, and
    /// the rows of JSON where it reads them.
    fn call(&mut self, which: Which) {
        self.which = Some(which);
        self.arguments = which.base();
        self.operand = which.operand().map(|_| base_operand());
        self.sample = which.reads_json().then(json_rows);
    }

    fn set(&mut self, parameter: &str, value: Value) {
        self.arguments.insert(parameter.to_owned(), value);
    }
}

/// Where the walk and Polars give a different dtype to what a call makes, in the words of how: the
/// class the grid holds a dtype to does not tell a width, a unit or a shape apart, so the dtype the
/// call makes is held to the dtype Polars plans for it, as its name says it, where both allow the
/// step.
pub(super) fn dtype_polars_gives(case: &Case) -> Option<String> {
    let step = &case.document.steps()[0];
    let dageist_engine_contract::Value::Many(items) = step.call().argument("exprs")? else {
        return None;
    };
    let dageist_engine_contract::Value::Expression(expression) = items.first()? else {
        return None;
    };
    let made = expression.links().last()?;
    let claimed = dageist_catalog::call::read_as(made, dageist_polars_fuzz::entry_of(made))?;
    let no_tables = |_: &str| None;
    let planned = dageist_polars_fuzz::panics::watch(|| {
        dageist_polars_fuzz::ask::plan(
            step,
            0,
            &case.working,
            dageist_polars_fuzz::ask::Connected::tables(&no_tables),
        )
    })
    .ok()??;
    let dageist_polars_fuzz::ask::Said::Dtype(_, said, _) = planned.traces.last()?.links.last()?
    else {
        return None;
    };
    let claimed = dageist_catalog::allowed::dtype_name(&claimed);
    (claimed != *said).then(|| format!("the call makes {claimed}, Polars plans {said}"))
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let spec = point.spec();
    let held = spec.as_ref().is_ok_and(|spec| spec.stand == select());
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case.as_ref().ok().filter(|_| held).map(dtype_polars_gives);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

/// Why the grids that cross the arguments stand in a select only.
const SELECT_ONLY_ARGUMENTS: &str = "every argument is crossed in a select only: a place does not \
     read an argument differently, except that Polars may not evaluate a call at a place, and the \
     refusals of the words, the paths, the operands, the bases and the seeds are Polars' or \
     Python's, whatever the place; the grid of every place crosses each method with the arguments \
     it is given where a cell varies nothing";

fn forms() -> Choices<Form> {
    Form::axis("form")
}

/// The grid of every class of receiver in every form, for each method with its base arguments.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-method-receivers")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which);
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every place, for each method with its base arguments, over a column of the class
/// that is its own, of text and of a whole number.
fn places_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-method-places")
        .axis(Stand::axis("place"), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which);
        })
        .axis(own_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The words of `form`: each `normalize` takes, and the words Python refuses, which are a word in
/// another case, no word, a word with a space beside it and the word of another method.
fn form_words() -> Choices<&'static str> {
    Choices::of(
        "form",
        [
            ("NFC", "NFC"),
            ("NFKC", "NFKC"),
            ("NFD", "NFD"),
            ("NFKD", "NFKD"),
            ("nfc", "nfc"),
            ("NFX", "NFX"),
            ("empty", ""),
            ("NFC with a space", "NFC "),
            ("hex", "hex"),
        ],
    )
}

/// The words of `encoding`, as [`form_words`] gives those of `form`.
fn encoding_words() -> Choices<&'static str> {
    Choices::of(
        "encoding",
        [
            ("hex", "hex"),
            ("base64", "base64"),
            ("HEX", "HEX"),
            ("utf8", "utf8"),
            ("base32", "base32"),
            ("empty", ""),
            ("hex with a space", "hex "),
            ("NFC", "NFC"),
        ],
    )
}

/// The grid of every word of `form` and of `encoding`, with the words Python refuses.
fn words_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut words = Choices::new("word");
    for (label, word) in form_words().iter() {
        words = words.with(format!("form {label}"), ("form", *word));
    }
    for (label, word) in encoding_words().iter() {
        words = words.with(format!("encoding {label}"), ("encoding", *word));
    }
    Grid::<Point>::new("value-method-words")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(words, |point, (parameter, word)| {
            point.call(if *parameter == "form" {
                Which::Normalize
            } else {
                Which::Encode
            });
            point.set(parameter, doc::choice(word));
        })
        .axis(own_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The JSON paths Polars reads, and those it refuses whatever the values, with the texts of the
/// framework's edges. The paths are the ones of the JSONPath syntax that its parser meets: the root
/// alone, a name, a wildcard, a deep scan, an index, a slice, a union and a filter.
const PATHS: [&str; 34] = [
    "$.a",
    "$",
    "$.*",
    "$..a",
    "$['a']",
    "$[0]",
    "$.a.b",
    "$.a[0]",
    "$.a[-1]",
    "$.a[1:2]",
    "$..*",
    "$.a[?(@.b>1)]",
    "$.a b",
    "$.a-b",
    "$.\u{e9}",
    "$.a[0,1]",
    "$.a['b','c']",
    "$.a$",
    "$.a'",
    "$.a,b",
    "$.a[?(@)]",
    "",
    "a",
    "$.",
    "$..",
    "$[",
    "$.a[",
    " $.a",
    "$[?(",
    "@.a",
    "$.a[(@.length-1)]",
    "$[,]",
    "$.a..",
    "$$",
];

/// The paths, as an axis: those of [`PATHS`], and the edge texts at the run's scale.
fn paths() -> Choices<String> {
    let mut axis = Choices::new("path");
    for path in PATHS {
        axis = axis.with(format!("{path:?}"), path.to_owned());
    }
    for (label, written) in literals::of_run(literals::edge_texts(), 4).iter() {
        if let Written::Text(text) = written
            && !PATHS.contains(&text.as_str())
        {
            axis = axis.with(label.to_owned(), text.clone());
        }
    }
    axis
}

/// The grid of every JSON path, over rows that hold JSON and rows that hold none.
fn paths_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-method-json-paths")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(
            methods("method", |which| which == Which::JsonPathMatch),
            |point, which| point.call(*which),
        )
        .axis(paths(), |point, path| {
            point.set("json_path", doc::string(path));
        })
        .axis(
            Choices::of("rows", [("JSON", true), ("no JSON", false)]),
            |point, json| {
                point.sample = Some(if *json { json_rows() } else { not_json_rows() });
            },
        )
        .axis(
            Choices::of(
                "receiver",
                [("String", World::get().column("String").clone())],
            )
            .leave_out(
                "every other class",
                "the method takes text and no other class, whatever its path: the grid of the \
                 receivers crosses every class",
            ),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every operand of `x_log_y` and `truncdiv`, beside a receiver of every class and a
/// whole number typed without a dtype.
fn operands_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut receivers = Choices::new("receiver");
    for (label, column) in World::get().columns_of_run("receiver").iter() {
        receivers = receivers.with(label, (column.clone(), Form::Column));
    }
    receivers = receivers.with(
        "an open whole number",
        (World::get().column("Int64").clone(), Form::OpenNumber),
    );
    Grid::<Point>::new("value-method-operands")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(
            methods("method", |which| which.operand().is_some()),
            |point, which| point.call(*which),
        )
        .axis(receivers, |point, (receiver, form)| {
            point.receiver = Some(receiver.clone());
            point.form = Some(*form);
        })
        .axis(operands("operand"), |point, operand| {
            point.operand = Some(operand.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The seeds a bound lies between: each side of nothing, and the edges of the whole numbers of 64 bits.
const SEED_EDGES: [i64; 6] = [i64::MIN, -1, 0, 1, i64::MAX - 1, i64::MAX];

/// The seeds `hash` is given: the whole numbers a quick run keeps one of each kind of, the edges of a
/// seed, which are each side of nothing and of the largest whole number of 64 bits, and the numbers
/// with a fraction at the run's scale, which a document holds no seed as.
fn seeds() -> Choices<Written> {
    let mut axis = Choices::new("seed");
    let mut kept: Vec<Written> = Vec::new();
    for (label, written) in whole_numbers().iter() {
        kept.push(written.clone());
        axis = axis.with(label.to_owned(), written.clone());
    }
    for number in SEED_EDGES {
        let written = Written::Integer(number);
        if !kept.contains(&written) {
            axis = axis.with(written.label(), written);
        }
    }
    for (label, written) in literals::of_run(literals::edge_floats(), 4).iter() {
        axis = axis.with(label.to_owned(), written.clone());
    }
    axis.leave_out(
        "9223372036854775808 to 18446744073709551615",
        "Python and Polars take a seed up to the largest unsigned whole number of 64 bits, and a \
         document holds a whole number of 64 bits with a sign, so a seed above its largest cannot \
         be written",
    )
}

/// A whole number as the number with a fraction a document writes it as for a parameter that takes
/// a number, which is the same value where a float of 64 bits holds it exactly.
fn written_as_a_number(number: i64) -> Option<Written> {
    let float = number as f64;
    // `as i128` does not saturate, as `as i64` does at the top.
    (float as i128 == i128::from(number)).then_some(Written::Float(float))
}

/// The bases `x_log_y` is given: the framework's edges of the numbers with a fraction at the run's
/// scale, the whole numbers a quick run keeps one of each kind of, written as numbers, and the bases
/// a logarithm reads differently, which that thinning may drop: zero, one, below zero, between zero
/// and one, and the bases of a decimal logarithm, of a binary one and of a natural one.
fn bases() -> Choices<Written> {
    let mut axis = Choices::new("base");
    let mut kept: Vec<Written> = Vec::new();
    for (label, written) in literals::of_run(literals::edge_floats(), 4).iter() {
        kept.push(written.clone());
        axis = axis.with(label.to_owned(), written.clone());
    }
    for (label, written) in whole_numbers().iter() {
        let Written::Integer(number) = written else {
            continue;
        };
        match written_as_a_number(*number) {
            Some(float) if !kept.contains(&float) => {
                axis = axis.with(format!("{label} as a number"), float.clone());
                kept.push(float);
            }
            Some(_) => {}
            None => {
                axis = axis.leave_out(
                    label.to_owned(),
                    "a whole number that a float of 64 bits does not hold exactly is written as the \
                     nearest float, which the edges of the numbers with a fraction hold",
                );
            }
        }
    }
    for number in [0.0, 1.0, -1.0, 0.5, 2.0, 10.0, std::f64::consts::E] {
        let written = Written::Float(number);
        if !kept.contains(&written) {
            axis = axis.with(written.label(), written);
        }
    }
    axis
}

/// The grid of the base of `x_log_y`, beside a receiver that is a float, a whole number and a text.
fn bases_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-method-bases")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(
            methods("method", |which| which == Which::XLogY),
            |point, which| point.call(*which),
        )
        .axis(bases(), |point, base| point.set("base", base.json()))
        .axis(own_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change what a base is read as: the grid of the \
                 receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The grid of the seed of `hash`.
fn seeds_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-method-seeds")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(
            methods("method", |which| which == Which::Hash),
            |point, which| point.call(*which),
        )
        .axis(seeds(), |point, seed| point.set("seed", seed.json()))
        .axis(own_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change what a seed is read as: the grid of the \
                 receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The settings of the methods, as an axis named `name`: each parameter that is a flag, a choice or
/// a number at the framework's edges, one at a time.
fn settings(name: &'static str) -> Choices<(Which, String, Map<String, Value>)> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        let Some(entry) = which.entry() else {
            // The cell is built from the method alone, and is unbuildable where the catalogue lacks
            // the entry.
            axis = axis.with(
                format!("{} defaults", which.id()),
                (which, "defaults".to_owned(), Map::new()),
            );
            continue;
        };
        for setting in axes::settings(entry, None).expect("settings of a method a grid can give") {
            let given = setting
                .arguments
                .as_object()
                .cloned()
                .expect("the arguments of a call");
            axis = axis.with(
                format!("{} {}", which.id(), setting.label),
                (which, setting.label.clone(), given),
            );
        }
    }
    axis
}

/// The grid of each setting of each method that is a flag, a choice or a number.
fn settings_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-method-settings")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(settings("setting"), |point, (which, _, given)| {
            point.call(*which);
            for (parameter, value) in given {
                if Some(parameter.as_str()) == which.operand() {
                    continue;
                }
                point.set(parameter, value.clone());
            }
        })
        .axis(own_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The labels of the words of the grid of the words that Python refuses: the words of
/// [`form_words`] and [`encoding_words`] that are not among those Python's own message lists,
/// `NFC`, `NFKC`, `NFD` and `NFKD` for `form` and `hex` and `base64` for `encoding`.
fn words_python_refuses() -> Vec<String> {
    let mut refused = Vec::new();
    for (label, word) in form_words().iter() {
        if !["NFC", "NFKC", "NFD", "NFKD"].contains(word) {
            refused.push(format!("form {label}"));
        }
    }
    for (label, word) in encoding_words().iter() {
        if !["hex", "base64"].contains(word) {
            refused.push(format!("encoding {label}"));
        }
    }
    refused
}

/// The labels of the seeds that are numbers with a fraction, or floats of any value.
fn float_seeds() -> Vec<String> {
    seeds()
        .iter()
        .filter(|(_, written)| matches!(written, Written::Float(_)))
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// What the document cannot write of the arguments, and what a place does to a call that the call
/// is not why of.
pub(super) fn known_arguments() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("word", words_python_refuses()),
            "a choice holds the words Python reads and no other, so a document cannot write a word \
             in another case, an empty word, a word with a space beside it or the word of another \
             method, which Python refuses with a ValueError before it asks Polars",
        )
        .saying("has no choice"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("seed", float_seeds()),
            "the seed of `hash` is a whole number in the document, so a number with a fraction, or \
             a float of any value, is no seed it can write; Python refuses a float as a seed with a \
             TypeError",
        )
        .saying("seed takes a whole number"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("place", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars takes \
             the condition as a Boolean, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("place", "having")
                .is("method", "Expr.str.json_path_match"),
            "a text typed in that holds no JSON gives a null at a path whatever the path is, which \
             Polars casts to the Boolean that a `having` needs, where the walk reads the dtype of \
             what the call gives, text, and refuses it, as it cannot infer an all-null result from \
             the text and the call (#257)",
        )
        .saying("rule having-casts-to-boolean"),
    ]
    .map(Known::shared)
    .into()
}

/// The operands, a number typed in at an edge and the other expression of a method, that the walk
/// and Polars read apart.
pub(super) fn known_operands() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new(),
            "the value does not cast to the dtype it is given: a whole number past its edges, a \
             float that overflows it or a number given the dtype Null. The step engine refuses the \
             step when it builds the literal, as Python's lit does, and the walk allows it, though it \
             could foretell it by casting the value as the catalogue does (#225)",
        )
        .saying_one_of(&["conversion from `", "casting from ", "cannot cast "]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("receiver", "an open whole number"),
            "a whole number typed in without a dtype is a receiver whose dtype the walk leaves not \
             known beside an operand of another dtype, where Polars reads it as a whole number of \
             32 bits and settles the pair (#227)",
        )
        .saying("the dtype before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().contains_one_of("operand", [" as none"]),
            "a number typed in without a dtype is an operand whose dtype the walk leaves not known, \
             where Polars settles it beside the receiver (#227)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("receiver", ["List(", "Array("]),
            "the tables do not measure the method on a list or an array of that element dtype, \
             which Polars may panic on, so the rule element-dtype-is-measured leaves it out: \
             stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("operand", ["List(", "Array("]),
            "the tables do not measure the method on a list or an array of that element dtype, \
             which Polars may panic on, so the rule element-dtype-is-measured leaves it out: \
             stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("operand", [" the first row"]),
            "the first row is one value on every table that has a row, which Polars meets with each \
             of the rows of the others or takes as one value, and the walk reads it as a count the \
             data decide, which is neither one value nor the table's rows: stricter by design",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.truncdiv")
                .contains_one_of("receiver", ["Boolean"])
                .contains_one_of("operand", ["Boolean"]),
            "Polars plans the division of a list or an array of Booleans by a Boolean, of a \
             Boolean by a list or an array of Booleans, or of a list or an array of Booleans by \
             another, as Booleans and divides them as whole numbers of 32 bits, so that its plan and its rows disagree, as they do for \
             `floordiv`, which the walk reports as the refusal at the rows, as it does where \
             Polars works out a schema of another dtype than the rows give: stricter by design \
             (a Polars bug candidate)",
        )
        .saying("and the rows give"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.truncdiv")
                .starts("receiver", "Decimal("),
            "Polars refuses to divide a decimal by zero when the rows run. The value decides, which \
             the walk does not read: a zero typed in, or a fraction that the whole dtype it is given \
             reads as zero (#370)",
        )
        .saying("division by zero Decimal"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("receiver", ["List("]),
            "Polars divides two lists of a row by one another elementwise and refuses lists of \
             different lengths when the rows run: the lengths the data hold decide, and a list typed \
             in as one value is a list of the length of its own",
        )
        .saying("list lengths differed"),
    ]
    .map(Known::shared)
    .into()
}

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(
        [
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().one_of("receiver", NO_CLASS),
                "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
                 what a call gives of one or whether it takes it, and does not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("place", "pivot aggregate"),
                "Polars lets an aggregate that gives a value for each row of its group stand in a \
                 pivot where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "the first row"),
                "the first row is one value on every table that has a row, which Polars meets with \
                 each of the rows of the others or takes as one value, and the walk reads it as a \
                 count the data decide, which is neither one value nor the table's rows: stricter \
                 by design",
            )
            .saying_one_of(&[
                "rule values-meet-in-count",
                "which is neither one value nor the table's rows, may not end an expression in",
            ]),
        ]
        .map(Known::shared),
    );
    known.extend(known_arguments());
    known.extend(known_operands());
    // A key that is wholly one value is taken whole by Polars and not evaluated.
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("place", KEYS)
                .one_of("form", ["one value", "a literal"]),
            "a key that is wholly one value, a literal or the one value of a column, is taken \
             whole by Polars whatever calls it holds, as a sort key or an order key of a window, \
             and is not evaluated: the walk refuses a call of such a key by what it refuses when it \
             is run (the limit of a key that is wholly one value)",
        )
        .shared(),
    );
    known
}

#[test]
fn every_receiver_of_a_value_method_is_what_polars_says() {
    receivers_grid().assert_agree(&known(), 1_600);
}

#[test]
fn a_value_method_is_what_polars_says_in_every_place() {
    places_grid().assert_agree(&known(), 4_560);
}

#[test]
fn every_word_of_form_and_encoding_is_what_python_and_polars_say() {
    words_grid().assert_agree(&known(), 72);
}

#[test]
fn every_json_path_is_what_polars_says() {
    paths_grid().assert_agree(&known(), 100);
}

#[test]
fn every_operand_of_x_log_y_and_truncdiv_is_what_polars_says() {
    operands_grid().assert_agree(&known(), 32_210);
}

#[test]
fn every_base_of_x_log_y_is_what_polars_says() {
    bases_grid().assert_agree(&known(), 96);
}

#[test]
fn every_seed_of_hash_is_what_python_and_polars_say() {
    seeds_grid().assert_agree(&known(), 45);
}

#[test]
fn every_setting_of_a_value_method_is_what_python_and_polars_say() {
    settings_grid().assert_agree(&known(), 100);
}
