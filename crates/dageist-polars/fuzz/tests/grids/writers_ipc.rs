//! The grids of this file hold `LazyFrame.sink_ipc` to Polars, on the harness of
//! [`writers`](super::writers). The harness writes the same table to a path of its own, as
//! Python's `sink_ipc` writes to a path, and reads each argument as Python's wrapper and binding
//! read it, apart from the builder. The two agree where both refuse, or both write the same bytes
//! and the file reads back as the table, its schema included. A file sink runs in one of Polars'
//! engines, the streaming engine, so no grid has an axis of engines.
//!
//! - `writer-sink-ipc-dtypes`: each column of every dtype of Python but `Object`, alone, in a
//!   `List`, in an `Array` and as the field of a `Struct`, on three rows and none, with no option
//!   and with each option but `path` changed.
//! - `writer-sink-ipc-options`: a table of several dtypes, with rows and none, and a table of no
//!   column, with each word of `compression`, `record_batch_size` at its edges, each value of each
//!   Boolean, several options together and each form of a relative or absolute path inside the
//!   folder of the cell.
//!
//! What the axes leave out, and why, each on its axis and named in the tally. Each cell writes in
//! a folder of its own that the harness made, inside `CARGO_TARGET_TMPDIR`, and the guard of
//! [`write_size`](dageist_polars_fuzz::write_size) counts the bytes of its file and of its level
//! before Polars is asked of it.

use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use dageist_catalog::choices::IPC_COMPRESSION;
use dageist_engine_contract::{Call, Value};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::files::Folder;
use dageist_polars_fuzz::{ask, panics, parity, write_size};
use polars::io::SerReader;
use polars::io::ipc::{IpcCompression, IpcReader, IpcWriterOptions};
use polars::lazy::dsl::{FileWriteFormat, SinkDestination, SinkTarget, UnifiedSinkArgs};
use polars::polars_utils::compression::ZstdLevel;
use polars::prelude::{CompatLevel, DataFrame, IntoLazy, LazyFrame, PlRefPath, Series};

use super::writers::{
    Format, Kind, Read, Wrap, Wrote, changed_writers, columns, is_the_table, judge_cell, rows,
    table_of, tables, wraps, writer_of,
};

/// The writer entry of an IPC file.
const ENTRY: &str = "LazyFrame.sink_ipc";

/// The absolute path of the file in the folder of a side.
const ABSOLUTE: &str = "{side}/out.arrow";

/// `record_batch_size` at each side of 0 and of the edge of `UInt32`.
const SIZES: [i64; 7] = [-1, 0, 1, 2, u32::MAX as i64, 1 << 32, i64::MAX];

/// The write of `table` to `path` as Python's `sink_ipc` plans it with the arguments of `writer`,
/// which the harness writes apart from the builder of the adapter.
fn python_write(writer: &Call, table: &DataFrame, path: &Path) -> Result<LazyFrame, String> {
    // A Boolean of the writer, of which Python refuses `None`.
    let flag = |name: &str, default: bool| match writer.argument(name) {
        None => Ok(default),
        Some(Value::Boolean(Some(flag))) => Ok(*flag),
        _ => Err(format!("{name} is no bool")),
    };
    let compression = match writer.argument("compression") {
        None => None,
        Some(Value::Choice(word)) => match word.as_str() {
            "uncompressed" => None,
            "lz4" => Some(IpcCompression::LZ4),
            "zstd" => Some(IpcCompression::ZSTD(ZstdLevel::default())),
            other => return Err(format!("no compression {other}")),
        },
        _ => return Err("compression is no str".to_owned()),
    };
    // A size that the binding takes as an unsigned integer.
    let record_batch_size = match writer.argument("record_batch_size") {
        None => None,
        Some(Value::Integer(size)) => Some(
            usize::try_from(*size).map_err(|_| "record_batch_size is out of range".to_owned())?,
        ),
        _ => return Err("record_batch_size is no integer".to_owned()),
    };
    let options = IpcWriterOptions {
        compression,
        compat_level: CompatLevel::newest(),
        record_batch_size,
        record_batch_statistics: false,
    };
    let sink_args = UnifiedSinkArgs {
        mkdir: flag("mkdir", false)?,
        maintain_order: flag("maintain_order", true)?,
        ..UnifiedSinkArgs::default()
    };
    let failed = |error: polars::error::PolarsError| ask::first_line(&error.to_string());
    let target = SinkTarget::Path(PlRefPath::try_from_path(path).map_err(failed)?);
    table
        .clone()
        .lazy()
        .sink(
            SinkDestination::File { target },
            FileWriteFormat::Ipc(options),
            sink_args,
        )
        .map_err(failed)
}

/// What reading the IPC file of `bytes` gives against `table`.
fn read_back(bytes: &[u8], _: &Call, table: &DataFrame) -> Read {
    let bytes = bytes.to_vec();
    let read = panics::watch(|| {
        IpcReader::new(Cursor::new(bytes.clone()))
            .finish()
            .map_err(|error| ask::first_line(&error.to_string()))
    })
    .unwrap_or_else(|panic| Err(format!("the read panics: {}", panic.message())));
    match read {
        Ok(read) if is_the_table(&read, table) => Read::Table,
        Ok(read) => Read::Another(format!("{:?} of {} rows", read.schema(), read.height())),
        Err(words) => Read::Unread(words),
    }
}

/// The IPC format.
const IPC: Format = Format {
    python_write,
    read_back,
};

#[derive(Default)]
struct Dtypes {
    column: Option<Series>,
    wrap: Option<Wrap>,
    rows: Option<usize>,
    writer: Option<Call>,
}

/// The lines of the dtypes.
fn known_of_the_dtypes() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("column", "array of width 0")
                .is("rows", "three rows"),
            "both write an `Array` of width 0, and Polars' IPC reader refuses one of width 0 in a \
             file with rows; dageist writes it as Polars does (#292)",
        )
        .saying("Cannot read zero sized arrays from IPC"),
    ]
}

#[test]
fn every_dtype_that_sink_ipc_writes_is_what_polars_writes() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "writer-sink-ipc-dtypes",
    )
    .expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Dtypes>::new("writer-sink-ipc-dtypes")
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(wraps(), |point, wrap| point.wrap = Some(*wrap))
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(changed_writers(ENTRY, ABSOLUTE), |point, writer| {
            point.writer = Some(writer.clone());
        })
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let wrap = point.wrap.expect("a wrap");
            let rows = point.rows.expect("rows");
            let call = point.writer.as_ref().expect("a writer");
            let outcome = match table_of(column, wrap, rows) {
                Ok(table) => {
                    let number = numbers.fetch_add(1, Ordering::Relaxed);
                    judge_cell(IPC, &folder, number, call, &table)
                }
                Err(words) => Wrote::Unbuildable(words),
            };
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_dtypes(), 400);
}

/// Each writer of the options, by its label.
fn option_writers() -> Vec<(String, Call)> {
    let word = |word: &str| ("compression", Value::Choice(word.to_owned()));
    let size = |size: i64| ("record_batch_size", Value::Integer(size));
    let absolute = |arguments| writer_of(ENTRY, ABSOLUTE, arguments);
    let mut writers = vec![("no option".to_owned(), absolute(Vec::new()))];
    for &codec in IPC_COMPRESSION {
        writers.push((format!("compression={codec}"), absolute(vec![word(codec)])));
        for rows in [1, 2] {
            writers.push((
                format!("compression={codec}, record_batch_size={rows}"),
                absolute(vec![word(codec), size(rows)]),
            ));
        }
    }
    for rows in SIZES {
        writers.push((
            format!("record_batch_size={rows}"),
            absolute(vec![size(rows)]),
        ));
    }
    let entry = dageist_catalog::entry(ENTRY).expect("the writer entry");
    for parameter in entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.kind() == dageist_catalog::Kind::Boolean)
    {
        let name = parameter.name();
        for (label, value) in [("True", Some(true)), ("False", Some(false)), ("None", None)] {
            writers.push((
                format!("{name}={label}"),
                absolute(vec![(name, Value::Boolean(value))]),
            ));
        }
    }
    writers.push((
        "several options".to_owned(),
        absolute(vec![
            word("zstd"),
            size(1),
            ("maintain_order", Value::Boolean(Some(false))),
            ("mkdir", Value::Boolean(Some(true))),
        ]),
    ));
    for (label, path) in [
        ("a relative path", "out.arrow"),
        ("a relative path into a folder", "x/out.arrow"),
        ("an ending of a codec", "out.zst"),
        ("a `.` part", "./out.arrow"),
        ("an empty part", "x//out.arrow"),
        ("a `..` part", "x/../out.arrow"),
        ("pattern characters", "out*?[1].arrow"),
        ("an empty path", ""),
    ] {
        writers.push((format!("path: {label}"), writer_of(ENTRY, path, Vec::new())));
    }
    writers
}

fn calls() -> Choices<Call> {
    Choices::of("writer", option_writers())
        .leave_out(
            "a path that leaves the folder, such as `~/a.arrow` or a URL",
            "the harness writes in the folders that it made alone; the catalogue's and the \
             editor's tests hold the rules of such a path",
        )
        .leave_out(
            "a folder of the path that does not exist",
            "the builder writes into a file that the caller opens, so the folder is the \
             caller's to make; the harness makes the folders that its paths read through",
        )
        .leave_out(
            "`compat_level`, `storage_options`, `credential_provider`, `sync_on_close`, `lazy`, \
             `engine`, `optimizations`, `_record_batch_statistics` and `sinked_paths_callback`",
            "each stays at its default, and the catalogue's tests hold that each argument of one \
             is refused",
        )
}

#[derive(Default)]
struct Options {
    table: Option<DataFrame>,
    writer: Option<Call>,
}

/// The lines of the options.
fn known_of_the_options() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("writer", ["maintain_order=None", "mkdir=None"]),
            "Python refuses `None` for each of these, a `bool`; no rule judges a `None` of a \
             Boolean, so the walk allows the writer, and the builder refuses it, as for a reader",
        )
        .saying("the builder refuses"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().one_of("writer", ["path: a `.` part", "path: an empty part"]),
            "dageist writes a relative path one way, as names joined by `/`, and Python writes \
             the file that the path names",
        )
        .saying("A relative path must be names joined by `/`"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().is("writer", "path: a `..` part"),
            "the text of a path with a `..` part does not say which file it names, as after a \
             link, and Python writes the file that the system finds",
        )
        .saying("A path must have no `..` part"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of(
                "writer",
                [
                    "record_batch_size=4294967296",
                    "record_batch_size=9223372036854775807",
                ],
            ),
            "Polars' IPC writer converts `record_batch_size` to its row index of 32 bits and \
             panics where it does not fit, on a table with no row too; the rule refuses it \
             before (#292)",
        )
        .saying("dageist refuses: the writer, record_batch_size"),
    ]
}

#[test]
fn every_option_of_sink_ipc_is_what_polars_writes() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "writer-sink-ipc-options",
    )
    .expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Options>::new("writer-sink-ipc-options")
        .axis(tables(), |point, table| {
            point.table = Some(table.clone());
        })
        .axis(calls(), |point, writer| point.writer = Some(writer.clone()))
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let call = point.writer.as_ref().expect("a writer");
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(IPC, &folder, number, call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_options(), 100);
}

/// The guard of a write is asked on each cell, and counts each writer of this file.
#[test]
fn the_guard_counts_each_writer_of_the_options() {
    let table = tables().get("three rows").expect("a table").clone();
    for (label, call) in option_writers() {
        assert!(
            write_size::size_of_a_write(&call, &table).is_some(),
            "{label}"
        );
    }
}
