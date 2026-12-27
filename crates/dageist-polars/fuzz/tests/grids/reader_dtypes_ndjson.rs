//! The grid of this file holds the dtypes of the `schema` and `schema_overrides` of
//! `polars.scan_ndjson` to Polars, on files of one key `n`. It is judged as the grids of
//! `readers_ndjson.rs` are: dageist judges the path and the arguments of the reader and reads the
//! opened file, and the harness asks Polars by a scan of its own of the path.
//!
//! The grid is named `reader-scan-ndjson-dtypes`. What it crosses, each in the in-memory and the
//! streaming engine and in the one Polars picks:
//!
//! - the dtype: each of [`dtype_samples`], every dtype that a document has a word for, with each
//!   time unit, a time zone of none, `UTC` and another, and lists to two levels, and more lists: of
//!   a `Time`, a `Duration`, a `Date`, a `Datetime` and a `Null`, at one level and at two, of a
//!   `Float64` at one level and a `String` at two, and of a `Time`, a `Duration` and an `Int64` at
//!   the deepest level that a document writes;
//! - what the file holds: a value of the dtype, another value, a `null` and no line;
//! - the parameter that gives the dtype: `schema` and `schema_overrides`;
//! - `ignore_errors` left out and `True`;
//! - no step, or a step after the reader: `head`, `tail`, a `select` of `len()`, a `select` of the
//!   column and a `filter`;
//! - what is asked: the schema or the rows.
//!
//! What the axes leave out: each other argument of `scan_ndjson`, which `readers_ndjson.rs`
//! crosses with a few dtypes, and the form of the path, which the grids of the reader entries
//! cross.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use dageist_engine_contract::{Call, NamedArgument, Value};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::dtype_samples::{Field, dtype_samples};
use dageist_polars_fuzz::files::{Folder, OUTSIDE};
use dageist_polars_fuzz::{panics, parity};
use polars::prelude::Engine;

use super::readers::{
    After, Asked, Form, Kind, Read, Written, afters, asks, compared, dageist_says, polars_says,
    write_cell,
};
use super::readers_csv::Arg;
use super::readers_ndjson::python_scan;

/// The count of lists in the deepest dtype that a document writes.
const DEEPEST_LIST: usize = 32;

/// A dtype that the grid writes, with the fields of a line that holds a value of it and another.
#[derive(Debug, Clone)]
struct Sample {
    word: &'static str,
    value: String,
    other: String,
}

/// The text that a JSON writes for `field`.
fn written(field: Field) -> String {
    match field {
        Field::Bare(text) => text.to_owned(),
        Field::Text(text) => format!("\"{text}\""),
        Field::Missing => "null".to_owned(),
    }
}

/// `value` inside `depth` lists.
fn nested(value: &str, depth: usize) -> String {
    format!("{}{value}{}", "[".repeat(depth), "]".repeat(depth))
}

/// The dtypes of [`dtype_samples`] and the lists beyond them.
fn samples() -> Vec<Sample> {
    let mut samples: Vec<Sample> = dtype_samples()
        .into_iter()
        .map(|sample| Sample {
            word: sample.word,
            value: written(sample.value),
            other: written(sample.other),
        })
        .collect();
    let time = "\"10:11:12\"";
    let lists: [(&str, usize, &str, &str); 13] = [
        ("List(Time)", 1, time, "1"),
        ("List(List(Time))", 2, time, "1"),
        ("List(Duration(time_unit='us'))", 1, "1", "\"x\""),
        ("List(List(Duration(time_unit='us')))", 2, "1", "\"x\""),
        ("List(Date)", 1, "\"2024-03-05\"", "\"x\""),
        ("List(List(Date))", 2, "\"2024-03-05\"", "\"x\""),
        (
            "List(Datetime(time_unit='us', time_zone=None))",
            1,
            "\"2024-03-05 10:11:12\"",
            "1",
        ),
        (
            "List(List(Datetime(time_unit='us', time_zone=None)))",
            2,
            "\"2024-03-05 10:11:12\"",
            "1",
        ),
        ("List(Null)", 1, "null", "1"),
        ("List(List(Null))", 2, "null", "1"),
        ("List(Float64)", 1, "1.5", "\"x\""),
        ("List(List(String))", 2, "\"a\"", "1"),
        ("List(Binary)", 1, "\"a\"", "1"),
    ];
    samples.extend(lists.map(|(word, depth, value, other)| Sample {
        word,
        value: nested(value, depth),
        other: nested(other, depth),
    }));
    // The deepest list that a document writes.
    for (inner, value) in [
        ("Time", time),
        ("Duration(time_unit='us')", "1"),
        ("Int64", "1"),
    ] {
        let word = format!(
            "{}{inner}{}",
            "List(".repeat(DEEPEST_LIST),
            ")".repeat(DEEPEST_LIST)
        );
        samples.push(Sample {
            word: word.leak(),
            value: nested(value, DEEPEST_LIST),
            other: nested("\"x\"", DEEPEST_LIST),
        });
    }
    samples
}

/// What the file of a cell holds under the key `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    Value,
    Other,
    Null,
    NoLine,
}

impl Held {
    const ALL: [Self; 4] = [Self::Value, Self::Other, Self::Null, Self::NoLine];

    const fn label(self) -> &'static str {
        match self {
            Self::Value => "a value of the dtype",
            Self::Other => "another value",
            Self::Null => "null",
            Self::NoLine => "no line",
        }
    }

    /// The bytes of the file of `sample`.
    fn bytes(self, sample: &Sample) -> Vec<u8> {
        let field = match self {
            Self::Value => &sample.value,
            Self::Other => &sample.other,
            Self::Null => "null",
            // A file of no byte, which Polars reads by a `schema` alone.
            Self::NoLine => return Vec::new(),
        };
        format!("{{\"n\":{field}}}\n").into_bytes()
    }
}

#[derive(Default)]
struct Point {
    sample: Option<usize>,
    held: Option<Held>,
    parameter: Option<&'static str>,
    ignore_errors: Option<bool>,
    after: Option<After>,
    asked: Option<Asked>,
    engine: Option<Engine>,
}

/// The words of the dtypes that the reader of JSON lines parses no string into: each unit of
/// `Duration` and `Time`, and each `List` that holds either, one list for each of the four.
fn unread(samples: &[Sample]) -> [Vec<&'static str>; 4] {
    let words = |of_group: fn(&str) -> bool| {
        samples
            .iter()
            .map(|sample| sample.word)
            .filter(|word| of_group(word))
            .collect()
    };
    [
        words(|word| word == "Time"),
        words(|word| word.starts_with("Duration(")),
        words(|word| word.starts_with("List(") && word.contains("Time)")),
        words(|word| word.starts_with("List(") && word.contains("Duration(")),
    ]
}

fn known(samples: &[Sample]) -> Vec<Known<Kind>> {
    let [time, duration, lists_of_time, lists_of_duration] = unread(samples);
    let rule = "The dtype of a column must be one that Polars reads from the file";
    let mut lines = Vec::new();
    // Each parameter and each dtype group has lines of its own, so that a rule that leaves one out
    // leaves its lines with no cell.
    for parameter in ["schema", "schema_overrides"] {
        for (words, is_list) in [
            (&time, false),
            (&duration, false),
            (&lists_of_time, true),
            (&lists_of_duration, true),
        ] {
            let pattern = |ignore_errors: &'static str| {
                Pattern::new()
                    .is("parameter", parameter)
                    .is("ignore_errors", ignore_errors)
                    .one_of("dtype", words.iter().copied())
            };
            let refused = |ignore_errors: &'static str, reason: &'static str| {
                Known::new(Kind::DageistRefusesOnly, pattern(ignore_errors), reason).saying(rule)
            };
            let differ = |ignore_errors: &'static str| {
                Known::new(
                    Kind::Differ,
                    pattern(ignore_errors),
                    "dageist refuses the dtype before the rows, and Polars refuses the rows of a \
                     file that holds a value of the column",
                )
                .saying(rule)
            };
            // With `schema_overrides`, Polars infers the column, and so gives no schema of a
            // file of no line.
            let needs_none = if parameter == "schema" {
                "Polars' reader of JSON lines parses no string as a `Time` or a `Duration`, and \
                 dageist refuses the dtype before it reads; Polars gives the schema, and what needs \
                 no value of the column, such as the rows of a file of `null` or of no line, or the \
                 `len()` of the rows"
            } else {
                "Polars' reader of JSON lines parses no string as a `Time` or a `Duration`, and \
                 dageist refuses the dtype before it reads; Polars gives the schema of a file from \
                 which it can infer the column, and what needs no value of it, such as the rows of \
                 a file of `null` or the `len()` of the rows"
            };
            lines.push(refused("left out", needs_none));
            lines.push(differ("left out"));
            if is_list {
                lines.push(refused(
                    "True",
                    "Polars' reader of JSON lines parses no string as a `Time` or a `Duration`, \
                     and in a `List` beside `ignore_errors` it gives a string as null and casts a \
                     number, with no error; dageist refuses the dtype",
                ));
            } else {
                lines.push(refused("True", needs_none));
                lines.push(differ("True"));
            }
        }
    }
    lines
}

/// The file of each sample and of what it holds, written before the cells are judged.
fn fixtures(folder: &Folder, samples: &[Sample]) -> HashMap<(usize, Held), Arc<Written>> {
    let mut written = HashMap::new();
    for (number, (sample, held)) in (0..samples.len())
        .flat_map(|sample| Held::ALL.map(|held| (sample, held)))
        .enumerate()
    {
        let bytes = held.bytes(&samples[sample]);
        written.insert(
            (sample, held),
            Arc::new(write_cell(
                folder,
                number,
                &bytes,
                &bytes,
                "ndjson",
                Form::Absolute,
            )),
        );
    }
    written
}

#[test]
fn every_dtype_of_a_reader_of_json_lines_is_what_polars_reads() {
    let samples = samples();
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "reader-scan-ndjson-dtypes",
    )
    .expect("a folder of this run");
    let files = fixtures(&folder, &samples);
    let verdicts =
        Grid::<Point>::new("reader-scan-ndjson-dtypes")
            .axis(
                Choices::of(
                    "dtype",
                    samples
                        .iter()
                        .enumerate()
                        .map(|(at, sample)| (sample.word, at)),
                ),
                |point, sample| point.sample = Some(*sample),
            )
            .axis(
                Choices::of("file", Held::ALL.map(|held| (held.label(), held))),
                |point, held| point.held = Some(*held),
            )
            .axis(
                Choices::of(
                    "parameter",
                    ["schema", "schema_overrides"].map(|name| (name, name)),
                )
                .leave_out(
                    "each other argument of `scan_ndjson`",
                    "the grid `reader-scan-ndjson` crosses them",
                ),
                |point, parameter| point.parameter = Some(*parameter),
            )
            .axis(
                Choices::of("ignore_errors", [("left out", false), ("True", true)]),
                |point, ignore| point.ignore_errors = Some(*ignore),
            )
            .axis(afters(), |point, after| point.after = Some(*after))
            .axis(asks(), |point, asked| point.asked = Some(*asked))
            .axis(axes::engines(), |point, engine| {
                point.engine = Some(*engine);
            })
            .judge(|point| {
                let at = point.sample.expect("a dtype");
                let held = point.held.expect("a file");
                let parameter = point.parameter.expect("a parameter");
                let after = point.after.expect("a step");
                let asked = point.asked.expect("what is asked");
                let engine = point.engine.expect("an engine");
                let cell = &files[&(at, held)];
                if cell.read.as_deref().is_some_and(|read| !folder.holds(read)) {
                    return Judged::new(Read::Unbuildable(OUTSIDE.to_owned()))
                        .second_judge(parity::unwired());
                }
                let mut given = vec![(parameter, Arg::ColumnN(samples[at].word))];
                if point.ignore_errors == Some(true) {
                    given.push(("ignore_errors", Arg::Boolean(Some(true))));
                }
                let arguments =
                    std::iter::once(NamedArgument::new("source", Value::Path(cell.text.clone())))
                        .chain(given.iter().map(|(parameter, value)| {
                            NamedArgument::new(*parameter, value.value())
                        }))
                        .collect();
                let call = Call::from_parts("polars.scan_ndjson", arguments);
                let outcome = panics::watch(|| {
                    compared(
                        dageist_says(cell, &call, after, "n", asked, engine),
                        polars_says(python_scan(&cell.python, &given), after, "n", asked, engine),
                    )
                })
                .unwrap_or_else(|panic| Read::PolarsPanicked(panic.message().to_owned()));
                Judged::new(outcome).second_judge(parity::unwired())
            });
    verdicts.assert_agree(&known(&samples), 10_000);
}

/// A line with objects nested a few hundred deep ends the process that reads it, and Polars reads
/// lists to 1023 levels. So each file of this grid holds one object at most, that of its line, and
/// lists no deeper than a document writes a dtype.
#[test]
fn no_file_of_the_dtypes_of_json_lines_nests_past_what_a_document_writes() {
    for sample in samples() {
        for held in Held::ALL {
            let bytes = held.bytes(&sample);
            let count = |byte| bytes.iter().filter(|&&found| found == byte).count();
            assert!(count(b'{') <= 1, "{} {}", sample.word, held.label());
            assert!(
                count(b'[') <= DEEPEST_LIST,
                "{} {}",
                sample.word,
                held.label()
            );
        }
    }
}
