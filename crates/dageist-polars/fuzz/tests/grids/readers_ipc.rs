//! The grid of this file holds `polars.scan_ipc` to Polars. dageist judges the path and each
//! argument of the reader, opens the file and reads the opened file. The harness asks Polars by a
//! scan of its own of the path, as Python's `pl.scan_ipc` with `glob=False` scans it. The two
//! agree where both refuse before the rows, or both give the same schema and the same rows.
//!
//! The grid is named `reader-scan-ipc`. What it crosses, each in the in-memory and the streaming
//! engine and in the one Polars picks:
//!
//! - the file: each of [`IpcContents`], among them files of rows, of no row and of no column, of
//!   every dtype of Python that an IPC file holds, with each codec and in several record batches,
//!   an `Array` of width 0, damaged and cut files and files of other formats;
//! - the call of the reader. Its path has each form of the grid of `polars.scan_parquet`. The
//!   absolute path is crossed with each other parameter at its edges: `n_rows`, `row_index_name`,
//!   `row_index_offset` with and without a name, and a row index beside `n_rows`;
//! - no step, or a step after the reader: `head`, `tail`, a `select` of `len()`, a `select` of a
//!   column, a `filter` and `slice(-2, 1)`, which takes the row before the last;
//! - what is asked: the schema or the rows.
//!
//! The harness writes what Python's wrapper and binding make of each argument apart from the
//! builder of the adapter. The steps, what is asked and the judge of a cell are those of each
//! reader entry.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: the forms of a path
//! that the grid of `polars.scan_parquet` leaves out, the parameters that `scan_ipc` holds at
//! their defaults, each refused for any argument, and an IPC file that states a length too large
//! to allocate, which can end the process.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use dageist_engine_contract::{Call, NamedArgument, Value};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::files::{Folder, IpcContents, OUTSIDE};
use dageist_polars_fuzz::{panics, parity};
use polars::prelude::{
    CastColumnsPolicy, Engine, ExtraColumnsPolicy, HiveOptions, IdxSize, IpcScanOptions, LazyFrame,
    MissingColumnsPolicy, PlRefPath, RowIndex, ScanSources, Slice, UnifiedScanArgs,
};

use super::readers::{
    After, Asked, Form, Kind, Read, Written, asks, compared, dageist_says, known_of_a_path,
    known_of_a_path_refused_at_the_rows, leaving_paths_out, polars_says, write_cell,
};
use super::readers_csv::{Arg, Given};

/// The largest offset at which the three rows of a file have a row index each: their offset and
/// their count of rows fit a `UInt32`.
const LAST_OFFSET: i64 = 4_294_967_292;

/// The count of rows at each side of 0 and of the edge of `UInt32`, and the largest integer that
/// a document holds.
pub(super) const ROW_COUNTS: [i64; 7] = [-1, 0, 1, 2, u32::MAX as i64, 1 << 32, i64::MAX];

/// The offsets at each side of 0, of the largest offset that three rows take and of the range of
/// `UInt32`.
pub(super) const OFFSETS: [i64; 8] = [
    -1,
    0,
    1,
    LAST_OFFSET,
    LAST_OFFSET + 1,
    u32::MAX as i64,
    1 << 32,
    i64::MAX,
];

/// The sets of arguments of `n_rows` and of the row index, with the name `i`, that the readers of
/// IPC, of lines and of JSON lines share.
pub(super) fn row_arguments() -> Vec<Given> {
    let mut given: Vec<Given> = Vec::new();
    for n_rows in ROW_COUNTS {
        given.push(vec![("n_rows", Arg::Integer(n_rows))]);
    }
    for offset in OFFSETS {
        given.push(vec![
            ("row_index_name", Arg::String("i")),
            ("row_index_offset", Arg::Integer(offset)),
        ]);
    }
    // The offset without a name, which Polars ignores.
    for offset in [-1, 1 << 32] {
        given.push(vec![("row_index_offset", Arg::Integer(offset))]);
    }
    // A row index beside `n_rows`: no row at the largest offset, and then, at one offset near the
    // edge, two rows whose index fits and three rows that overflow it.
    for (n_rows, offset) in [
        (0, i64::from(u32::MAX)),
        (2, LAST_OFFSET + 1),
        (3, LAST_OFFSET + 1),
    ] {
        given.push(vec![
            ("row_index_name", Arg::String("i")),
            ("row_index_offset", Arg::Integer(offset)),
            ("n_rows", Arg::Integer(n_rows)),
        ]);
    }
    given
}

/// Each set of arguments that the absolute path is crossed with.
fn arguments() -> Vec<Given> {
    let mut given = row_arguments();
    // The name of a row index: a new one, the column of one file, a column of most, a name of one
    // character past ASCII, a selector of every column, a regular expression and empty.
    for name in ["i", "index", "n", "é", "*", "^a$", ""] {
        given.push(vec![("row_index_name", Arg::String(name))]);
    }
    given
}

/// The call of a cell: the form of the path, and what it gives beside it.
#[derive(Debug, Clone)]
pub(super) struct Asking {
    pub(super) form: Form,
    pub(super) given: Given,
}

impl Asking {
    /// The form of the path and each argument, joined by `", "`.
    pub(super) fn label(&self) -> String {
        let mut parts = vec![self.form.label().to_owned()];
        parts.extend(
            self.given
                .iter()
                .map(|(parameter, value)| value.part(parameter)),
        );
        parts.join(", ")
    }

    /// The call of the reader `entry` of `source` with these arguments, as a document writes it.
    pub(super) fn call(&self, entry: &'static str, source: &str) -> Call {
        let source = NamedArgument::new("source", Value::Path(source.to_owned()));
        let given = self
            .given
            .iter()
            .map(|(parameter, value)| NamedArgument::new(*parameter, value.value()));
        Call::from_parts(entry, std::iter::once(source).chain(given).collect())
    }
}

/// Every call: each form of a path alone, and the absolute path with each set of `arguments`.
pub(super) fn askings(arguments: Vec<Given>) -> Vec<Asking> {
    let forms = Form::ALL.map(|form| Asking {
        form,
        given: Vec::new(),
    });
    forms
        .into_iter()
        .chain(arguments.into_iter().map(|given| Asking {
            form: Form::Absolute,
            given,
        }))
        .collect()
}

/// The argument that `given` gives `parameter`.
pub(super) fn argument(given: &Given, parameter: &str) -> Option<Arg> {
    given
        .iter()
        .find(|(name, _)| *name == parameter)
        .map(|(_, value)| *value)
}

/// The scan options that Python's wrappers of `scan_ipc` and `scan_lines` give with
/// `glob=False`, with `cache` and what the binding makes of `n_rows` and the row index, which the
/// harness writes apart from the builder of the adapter.
pub(super) fn python_options(given: &Given, cache: bool) -> Result<UnifiedScanArgs, String> {
    // The binding converts each integer to its unsigned type, and raises where it cannot.
    let pre_slice = match argument(given, "n_rows") {
        Some(Arg::Integer(n_rows)) => Some(
            usize::try_from(n_rows)
                .map(|len| Slice::Positive { offset: 0, len })
                .map_err(|_| "n_rows is out of range for its unsigned type".to_owned())?,
        ),
        _ => None,
    };
    // Python's wrapper passes the offset only beside a name.
    let row_index = match argument(given, "row_index_name") {
        Some(Arg::String(name)) => {
            let offset = match argument(given, "row_index_offset") {
                Some(Arg::Integer(offset)) => offset,
                _ => 0,
            };
            let offset = IdxSize::try_from(offset)
                .map_err(|_| "row_index_offset is out of range for its unsigned type".to_owned())?;
            Some(RowIndex {
                name: name.into(),
                offset,
            })
        }
        _ => None,
    };
    Ok(UnifiedScanArgs {
        hive_options: HiveOptions {
            enabled: None,
            hive_start_idx: 0,
            schema: None,
            try_parse_dates: true,
        },
        cache,
        glob: false,
        pre_slice,
        row_index,
        cast_columns_policy: CastColumnsPolicy::ERROR_ON_MISMATCH,
        missing_columns_policy: MissingColumnsPolicy::Raise,
        extra_columns_policy: ExtraColumnsPolicy::Raise,
        ..UnifiedScanArgs::default()
    })
}

/// The scan of `path` as Python's `pl.scan_ipc(path, glob=False, ...)` builds it with `given`.
fn python_scan(path: &str, given: &Given) -> Result<LazyFrame, String> {
    let scan = python_options(given, false)?;
    let options = IpcScanOptions {
        record_batch_statistics: false,
        checked: Default::default(),
    };
    let sources = ScanSources::Paths(vec![PlRefPath::new(path)].into());
    LazyFrame::scan_ipc_sources(sources, options, scan).map_err(|error| error.to_string())
}

#[derive(Default)]
struct Point {
    contents: Option<IpcContents>,
    asking: Option<Asking>,
    after: Option<After>,
    asked: Option<Asked>,
    engine: Option<Engine>,
}

fn files() -> Choices<IpcContents> {
    Choices::of(
        "file",
        IpcContents::ALL.map(|contents| (contents.label(), contents)),
    )
    .leave_out(
        "an IPC file that states a length too large to allocate",
        "such a file can end the process. Each file of the grid holds the buffer lengths that \
         Polars writes, or is one that Polars refuses before it reads a buffer length (#292)",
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
            ("a slice from the end", After::Slice(-2)),
        ],
    )
}

/// The files whose columns and rows Polars gives with each argument at its default.
const READABLE: [IpcContents; 12] = [
    IpcContents::Rows,
    IpcContents::HeaderAlone,
    IpcContents::NoColumn,
    IpcContents::NoColumnOfThreeRows,
    IpcContents::Nulls,
    IpcContents::IndexColumn,
    IpcContents::RecordBatches,
    IpcContents::Lz4,
    IpcContents::Zstd,
    IpcContents::EveryDtype,
    IpcContents::EveryDtypeInBatches,
    IpcContents::DamagedFirstMagic,
];

/// The files whose columns Polars gives, and whose rows it refuses, with each argument at its
/// default.
const REFUSED_AT_THE_ROWS: [IpcContents; 2] =
    [IpcContents::ArrayOfWidth0, IpcContents::ByteOrderMark];

/// The files of three rows among [`READABLE`].
const THREE_ROWS: [IpcContents; 10] = [
    IpcContents::Rows,
    IpcContents::NoColumnOfThreeRows,
    IpcContents::Nulls,
    IpcContents::IndexColumn,
    IpcContents::RecordBatches,
    IpcContents::Lz4,
    IpcContents::Zstd,
    IpcContents::EveryDtype,
    IpcContents::EveryDtypeInBatches,
    IpcContents::DamagedFirstMagic,
];

fn known() -> Vec<Known<Kind>> {
    let readable: Vec<&str> = READABLE
        .iter()
        .chain(&REFUSED_AT_THE_ROWS)
        .map(|contents| contents.label())
        .collect();
    let mut lines = known_of_a_path(&readable);
    lines.extend(known_of_a_path_refused_at_the_rows(
        &REFUSED_AT_THE_ROWS.map(IpcContents::label),
    ));
    // A release build does not check the addition, and wraps the row index with no error.
    if cfg!(debug_assertions) {
        lines.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .one_of(
                        "call",
                        ["absolute, row_index_name=\"i\", row_index_offset=4294967295"],
                    )
                    .one_of("file", THREE_ROWS.map(IpcContents::label))
                    .one_of("step", ["tail", "a slice from the end"])
                    .one_of("asked", ["the rows"]),
                "the scan of IPC adds the count of rows that a slice from the end skips to the \
                 row index offset with no check, so a debug build panics and a release build wraps \
                 the row index with no error; a Polars bug candidate (#292)",
            )
            .saying("attempt to add with overflow"),
        );
    }
    lines
}

#[test]
fn every_ipc_file_a_reader_reads_is_what_polars_reads() {
    let folder = Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), "reader-scan-ipc")
        .expect("a folder of this run");
    let rows = IpcContents::Rows.bytes();
    let mut written: HashMap<(&'static str, &'static str), Arc<Written>> = HashMap::new();
    for (number, (contents, form)) in IpcContents::ALL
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
                "ipc",
                form,
            )),
        );
    }
    let verdicts = Grid::<Point>::new("reader-scan-ipc")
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
            let call = asking.call("polars.scan_ipc", &cell.text);
            let outcome = panics::watch(|| {
                compared(
                    dageist_says(cell, &call, after, "n", asked, engine),
                    polars_says(
                        python_scan(&cell.python, &asking.given),
                        after,
                        "n",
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
