//! The grid of this file holds `polars.scan_lines` to Polars. dageist judges the path and each
//! argument of the reader, opens the file and reads the opened file. The harness asks Polars by a
//! scan of its own of the path, as Python's `pl.scan_lines` with `glob=False` scans it. The two
//! agree where both refuse before the rows, or both give the same schema and the same rows.
//!
//! The grid is named `reader-scan-lines`. What it crosses, each in the in-memory and the
//! streaming engine and in the one Polars picks:
//!
//! - the file: each of [`LineContents`], among them files of lines and of no byte, each line end,
//!   blank lines, a byte order mark, control characters, bytes that are not UTF-8, compressed, cut
//!   and damaged bytes, text that begins as compressed bytes do and files of other formats;
//! - the call of the reader. Its path has each form of the grid of `polars.scan_parquet`. The
//!   absolute path is crossed with each other parameter at its edges: `name`, `n_rows`,
//!   `row_index_name`, `row_index_offset` with and without a name, a row index beside `n_rows`, and
//!   `name` beside `row_index_name`, alike and not;
//! - no step, or a step after the reader: `head`, `tail`, a `select` of `len()`, which counts the
//!   lines and reads none as a string, a `select` of the column of the lines, a `filter` of it and
//!   `slice(-3, 1)`, which takes fewer rows than it counts back;
//! - what is asked: the schema or the rows.
//!
//! The harness writes what Python's wrapper and binding make of each argument apart from the
//! builder of the adapter. The steps, what is asked and the judge of a cell are those of each
//! reader entry.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: the forms of a path
//! that the grid of `polars.scan_parquet` leaves out, the parameters that `scan_lines` holds at
//! their defaults, each refused for any argument, and whether a slice from the end gives the
//! right rows.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::files::{Folder, LineContents, OUTSIDE};
use dageist_polars_fuzz::{panics, parity};
use polars::prelude::{DslBuilder, Engine, LazyFrame, PlRefPath, ScanSources};

use super::readers::{
    After, Asked, Form, Kind, REFUSED_PATHS, Read, Written, asks, compared, dageist_says,
    known_of_a_path_refused_at_the_rows, leaving_paths_out, polars_says, write_cell,
};
use super::readers_csv::{Arg, Given};
use super::readers_ipc::{Asking, argument, askings, python_options, row_arguments};

/// Each set of arguments that the absolute path is crossed with.
fn arguments() -> Vec<Given> {
    let mut given = row_arguments();
    // The name of the column of the lines: its default written, a new one, empty, a name of one
    // character past ASCII, a selector of every column, a regular expression and the names that a
    // row index of this grid has.
    for name in ["line", "x", "", "é", "*", "^a$", "i", "index"] {
        given.push(vec![("name", Arg::String(name))]);
    }
    // The name of a row index: a new one, the default name of the column of the lines, empty, and
    // those of `name`.
    for name in ["i", "line", "index", "", "é", "*", "^a$"] {
        given.push(vec![("row_index_name", Arg::String(name))]);
    }
    // `name` beside `row_index_name`: alike, the default written among them, and not.
    for (name, index) in [
        ("x", "x"),
        ("", ""),
        ("é", "é"),
        ("line", "line"),
        ("x", "line"),
        ("x", "i"),
        ("i", "x"),
    ] {
        given.push(vec![
            ("name", Arg::String(name)),
            ("row_index_name", Arg::String(index)),
        ]);
    }
    // A row index named as the column of the lines beside `n_rows` and beside an offset.
    for (parameter, value) in [("n_rows", 0), ("n_rows", 2), ("row_index_offset", 5)] {
        given.push(vec![
            ("row_index_name", Arg::String("line")),
            (parameter, Arg::Integer(value)),
        ]);
    }
    given
}

/// The name of the column of the lines that `given` gives.
fn column_of(given: &Given) -> &'static str {
    match argument(given, "name") {
        Some(Arg::String(name)) => name,
        _ => "line",
    }
}

/// The scan of `path` as Python's `pl.scan_lines(path, glob=False, ...)` builds it with `given`.
fn python_scan(path: &str, given: &Given) -> Result<LazyFrame, String> {
    // Python's wrapper gives no `cache`, so it has the default of its scan options, `True`.
    let scan = python_options(given, true)?;
    let sources = ScanSources::Paths(vec![PlRefPath::new(path)].into());
    DslBuilder::scan_lines(sources, scan, column_of(given).into())
        .map(|plan| plan.build().into())
        .map_err(|error| error.to_string())
}

#[derive(Default)]
struct Point {
    contents: Option<LineContents>,
    asking: Option<Asking>,
    after: Option<After>,
    asked: Option<Asked>,
    engine: Option<Engine>,
}

fn files() -> Choices<LineContents> {
    Choices::of(
        "file",
        LineContents::ALL.map(|contents| (contents.label(), contents)),
    )
}

fn calls() -> Choices<Asking> {
    leaving_paths_out(Choices::of(
        "call",
        askings(arguments())
            .into_iter()
            .map(|asking| (asking.label(), asking)),
    ))
    .leave_out(
        "each parameter that the entry holds",
        "each stays at its default, and the catalogue's tests hold that each argument of one is \
         refused",
    )
}

fn steps() -> Choices<After> {
    Choices::of(
        "step",
        [
            ("none", After::Nothing),
            ("head", After::Head),
            ("tail", After::Tail),
            ("len()", After::Len),
            ("a column", After::Column),
            ("filter", After::Filter),
            ("a slice from the end", After::SliceFromEnd(-3)),
        ],
    )
    // Both sides scan with the same Polars, so a slice from the end agrees where its rows are
    // wrong.
    .leave_out(
        "whether a slice from the end gives the right rows",
        "in the pinned release, a slice from the end of the lines that takes fewer rows than it \
         counts back does not count some empty lines that it passes, and dageist and the Polars \
         that judges it share the fault (#292); a value test of the adapter shows the rows",
    )
}

/// The files whose rows Polars refuses with each argument at its default: it cannot decompress
/// them, or a line of them is not UTF-8. `len()` answers only for those that Polars does not take
/// as compressed, whose lines it counts: the files that are not UTF-8, the Parquet file and the
/// IPC file.
const REFUSED_AT_THE_ROWS: [LineContents; 11] = [
    LineContents::NotUtf8,
    LineContents::Latin1,
    LineContents::Utf16,
    LineContents::CutGzip,
    LineContents::CutZstd,
    LineContents::DamagedGzip,
    LineContents::DamagedZstd,
    LineContents::BeginsAsZlib,
    LineContents::BeginsAsZstd,
    LineContents::Parquet,
    LineContents::Ipc,
];

/// The calls whose `row_index_name` is the default name of the column of the lines, and which
/// write no `name`.
const ROW_INDEX_OF_THE_DEFAULT_NAME: [&str; 4] = [
    "absolute, row_index_name=\"line\"",
    "absolute, row_index_name=\"line\", n_rows=0",
    "absolute, row_index_name=\"line\", n_rows=2",
    "absolute, row_index_name=\"line\", row_index_offset=5",
];

/// The calls whose `row_index_name` is the `name` that they write.
const ROW_INDEX_OF_A_WRITTEN_NAME: [&str; 4] = [
    "absolute, name=\"x\", row_index_name=\"x\"",
    "absolute, name=\"\", row_index_name=\"\"",
    "absolute, name=\"é\", row_index_name=\"é\"",
    "absolute, name=\"line\", row_index_name=\"line\"",
];

/// The lines of the forms of a path that dageist refuses. Polars gives the column of the lines
/// without opening a file, so at schema resolution each form differs on each file. At the rows,
/// `len()` also answers on the files of invalid UTF-8, of Latin-1 and of UTF-16, on the Parquet
/// file and on the IPC file, since it counts the lines. `slice(-3, 1)` also answers on the first
/// three.
fn known_of_the_paths() -> Vec<Known<Kind>> {
    let mut lines = Vec::new();
    for (forms, rule, reason) in REFUSED_PATHS {
        let pattern = |asked| {
            Pattern::new()
                .has_one_of("call", forms.iter().copied())
                .one_of("asked", [asked])
        };
        lines.push(
            Known::new(
                Kind::DageistRefusesOnly,
                pattern("the schema"),
                "dageist refuses the path, and Polars gives the column of the lines without \
                 opening a file",
            )
            .saying(rule),
        );
        lines.push(Known::new(Kind::DageistRefusesOnly, pattern("the rows"), reason).saying(rule));
    }
    lines.extend(known_of_a_path_refused_at_the_rows(
        &REFUSED_AT_THE_ROWS.map(LineContents::label),
    ));
    lines
}

/// The lines of a form of a path that names no file of the run, `form`, whose refusal by dageist
/// says `saying`.
fn known_of_no_file(
    form: &'static str,
    saying: &'static str,
    at_the_schema: &'static str,
    at_the_rows: &'static str,
) -> [Known<Kind>; 2] {
    let pattern = |asked| {
        Pattern::new()
            .has_one_of("call", [form])
            .one_of("asked", [asked])
    };
    [
        Known::new(
            Kind::DageistRefusesOnly,
            pattern("the schema"),
            at_the_schema,
        )
        .saying(saying),
        Known::new(Kind::Differ, pattern("the rows"), at_the_rows).saying(saying),
    ]
}

/// The lines of the rule on a row index named as the column of the lines, which Polars does not
/// check, for `calls`.
fn known_of_the_row_index(calls: [&'static str; 4]) -> [Known<Kind>; 2] {
    let pattern = || Pattern::new().one_of("call", calls);
    let saying = "`row_index_name` must differ from `name`";
    [
        Known::new(
            Kind::DageistRefusesOnly,
            pattern(),
            "Polars does not check a row index named as the column of the lines: it puts the row \
             index in the place of that column and gives it alone, with no error; a Polars bug \
             candidate (#292)",
        )
        .saying(saying),
        Known::new(
            Kind::Differ,
            pattern()
                .one_of("file", REFUSED_AT_THE_ROWS.map(LineContents::label))
                .one_of("asked", ["the rows"]),
            "dageist refuses the row index before the rows, and Polars refuses only the rows, of a \
             file that it cannot read",
        )
        .saying(saying),
    ]
}

fn known() -> Vec<Known<Kind>> {
    let mut lines = known_of_the_paths();
    lines.extend(known_of_no_file(
        "an empty path",
        "A path must not be empty",
        "dageist refuses an empty path, and Polars gives the column of the lines without opening \
         a file",
        "dageist refuses an empty path before the rows, and Polars refuses only the rows, of a \
         file that it cannot find",
    ));
    lines.extend(known_of_no_file(
        "no file",
        "No such file",
        "a missing file is a problem of the node, since dageist opens the file before it asks for \
         a schema, and Polars gives the column of the lines without opening it",
        "dageist refuses a missing file when it opens it, and Polars refuses it only at the rows",
    ));
    // The calls of the default name and those that write `name` have lines of their own, so that a
    // rule that stops refusing either leaves a line that names no cell.
    lines.extend(known_of_the_row_index(ROW_INDEX_OF_THE_DEFAULT_NAME));
    lines.extend(known_of_the_row_index(ROW_INDEX_OF_A_WRITTEN_NAME));
    lines
}

#[test]
fn every_file_of_lines_a_reader_reads_is_what_polars_reads() {
    let folder = Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), "reader-scan-lines")
        .expect("a folder of this run");
    let rows = LineContents::Rows.bytes();
    let mut written: HashMap<(&'static str, &'static str), Arc<Written>> = HashMap::new();
    for (number, (contents, form)) in LineContents::ALL
        .into_iter()
        .flat_map(|contents| Form::ALL.map(|form| (contents, form)))
        .enumerate()
    {
        written.insert(
            (contents.label(), form.label()),
            Arc::new(write_cell(
                &folder,
                number,
                &contents.bytes(),
                &rows,
                "txt",
                form,
            )),
        );
    }
    let verdicts = Grid::<Point>::new("reader-scan-lines")
        .axis(files(), |point, contents| point.contents = Some(*contents))
        .axis(calls(), |point, asking| point.asking = Some(asking.clone()))
        .axis(steps(), |point, after| point.after = Some(*after))
        .axis(asks(), |point, asked| point.asked = Some(*asked))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(|point| {
            let contents = point.contents.expect("a file");
            let asking = point.asking.as_ref().expect("a call");
            let after = point.after.expect("a step");
            let asked = point.asked.expect("what is asked");
            let engine = point.engine.expect("an engine");
            let cell = &written[&(contents.label(), asking.form.label())];
            if cell.read.as_deref().is_some_and(|read| !folder.holds(read)) {
                return Judged::new(Read::Unbuildable(OUTSIDE.to_owned()))
                    .second_judge(parity::unwired());
            }
            let call = asking.call("polars.scan_lines", &cell.text);
            let column = column_of(&asking.given);
            let outcome = panics::watch(|| {
                compared(
                    dageist_says(cell, &call, after, column, asked, engine),
                    polars_says(
                        python_scan(&cell.python, &asking.given),
                        after,
                        column,
                        asked,
                        engine,
                    ),
                )
            })
            .unwrap_or_else(|panic| Read::PolarsPanicked(panic.message().to_owned()));
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known(), 20_000);
}
