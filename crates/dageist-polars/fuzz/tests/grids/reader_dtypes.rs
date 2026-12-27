//! The grid of this file holds the dtypes of the `schema` and `schema_overrides` of
//! `polars.scan_csv` to Polars, on files of one column `n`. It is judged as the grid of
//! `readers_csv.rs` is: dageist judges the path and the arguments of the reader and reads the
//! opened file, and the harness asks Polars by a scan of its own of the path.
//!
//! The grid is named `reader-scan-csv-dtypes`. What it crosses, each in the in-memory and the
//! streaming engine and in the one Polars picks:
//!
//! - the dtype: each of [`dtype_samples`], every dtype that a document has a word for, with each
//!   time unit, a time zone of none, `UTC` and another, and lists to two levels;
//! - what the file holds: a value of the dtype, another value and no row;
//! - the parameter that gives the dtype: `schema` and `schema_overrides`;
//! - `ignore_errors` left out and `True`;
//! - no step, or a step after the reader: `head`, `tail`, a `select` of `len()`, a `select` of the
//!   column and a `filter`;
//! - what is asked: the schema or the rows.
//!
//! What the axes leave out: each other argument of `scan_csv`, which `readers_csv.rs` crosses with
//! a few dtypes, and the form of the path, which the grids of the reader entries cross.
//!
//! The dtypes and their fields are the harness library's, so that a grid of another reader writes
//! the same ones in its own format.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use dageist_engine_contract::{Call, NamedArgument, Value};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::dtype_samples::{DtypeSample, Field, dtype_samples};
use dageist_polars_fuzz::files::{Folder, OUTSIDE};
use dageist_polars_fuzz::{panics, parity};
use polars::prelude::Engine;

use super::readers::{
    After, Asked, Form, Kind, Read, Written, afters, asks, compared, dageist_says, polars_says,
    write_cell,
};
use super::readers_csv::{Arg, python_scan};

/// What the file of a cell holds under the header `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    Value,
    Other,
    NoRow,
}

impl Held {
    const ALL: [Self; 3] = [Self::Value, Self::Other, Self::NoRow];

    const fn label(self) -> &'static str {
        match self {
            Self::Value => "a value of the dtype",
            Self::Other => "another value",
            Self::NoRow => "no row",
        }
    }

    /// The bytes of the CSV file of `sample`.
    fn bytes(self, sample: &DtypeSample) -> Vec<u8> {
        let field = match self {
            Self::Value => Some(sample.value),
            Self::Other => Some(sample.other),
            Self::NoRow => None,
        };
        let row = field.map_or_else(String::new, |field| format!("{}\n", written(field)));
        format!("n\n{row}").into_bytes()
    }
}

/// The text of `field` in a CSV, quoted where it holds a separator or a quote.
fn written(field: Field) -> String {
    let text = match field {
        Field::Bare(text) | Field::Text(text) => text,
        Field::Missing => "",
    };
    if text.contains([',', '"']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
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

/// The words of the dtypes of which the CSV reader reads no value, one list for each of the four
/// dtype groups: `Null`, each unit of `Duration`, each `List` and `Binary`.
fn unread(samples: &[DtypeSample]) -> [Vec<&'static str>; 4] {
    let words = |of_group: fn(&str) -> bool| {
        samples
            .iter()
            .map(|sample| sample.word)
            .filter(|word| of_group(word))
            .collect()
    };
    [
        words(|word| word == "Null"),
        words(|word| word.starts_with("Duration(")),
        words(|word| word.starts_with("List(")),
        words(|word| word == "Binary"),
    ]
}

fn known(samples: &[DtypeSample]) -> Vec<Known<Kind>> {
    let groups = unread(samples);
    let rule = "The dtype of a column must be one that Polars reads from the file";
    let mut lines = Vec::new();
    // Each parameter and each dtype group has lines of its own, so that a rule that leaves one out
    // leaves its lines with no cell.
    for parameter in ["schema", "schema_overrides"] {
        for words in &groups {
            let pattern = || {
                Pattern::new()
                    .is("parameter", parameter)
                    .one_of("dtype", words.iter().copied())
            };
            lines.extend([
                Known::new(
                    Kind::DageistRefusesOnly,
                    pattern(),
                    "Polars' CSV reader reads no value of `Null`, `Duration`, `List` or \
                     `Binary`, and dageist refuses the dtype before it reads; Polars gives the schema, and it \
                     gives the rows of a file with no row and the `len()` of the rows of each file",
                )
                .saying(rule),
                Known::new(
                    Kind::Differ,
                    pattern(),
                    "dageist refuses the dtype before the rows, and Polars refuses the rows of a \
                     file that holds a value or a field of a column of it",
                )
                .saying(rule),
            ]);
        }
    }
    lines
}

/// The file of each sample and of what it holds, written before the cells are judged.
fn fixtures(folder: &Folder, samples: &[DtypeSample]) -> HashMap<(usize, Held), Arc<Written>> {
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
                "csv",
                Form::Absolute,
            )),
        );
    }
    written
}

#[test]
fn every_dtype_of_a_csv_reader_is_what_polars_reads() {
    let samples = dtype_samples();
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "reader-scan-csv-dtypes",
    )
    .expect("a folder of this run");
    let files = fixtures(&folder, &samples);
    let verdicts =
        Grid::<Point>::new("reader-scan-csv-dtypes")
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
                    "each other argument of `scan_csv`",
                    "the grid `reader-scan-csv` crosses them",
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
                let call = Call::from_parts("polars.scan_csv", arguments);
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
