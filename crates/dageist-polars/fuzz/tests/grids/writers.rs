//! The grids of this file hold `LazyFrame.sink_parquet` to Polars, and hold the harness of the
//! writers that the grids of the other writers share. dageist judges the path, the
//! arguments of the writer and the table, and writes through the builder of the adapter into a file
//! that the harness opened. The harness writes the same table to a path of its own, as Python's
//! `sink_parquet` writes to a path, and reads each argument as Python's wrapper and binding read
//! it, apart from the builder. The two agree where both refuse, or both write the same bytes and
//! each file reads back as the table, its schema included. A file sink runs in one of Polars'
//! engines, the streaming engine, so no grid has an axis of engines.
//!
//! In each grid the verdict of the walk stands apart from what follows it in the engine, the
//! builder and the write, so that a writer that the walk allows and Polars refuses is a
//! disagreement, though the engine refuses it too.
//!
//! `writer-sink-parquet-dtypes` crosses:
//!
//! - the column: each column of every dtype of Python that Polars writes, those of the world among
//!   them, with a `Map` and a `Struct` of no field, a `Map` and an extension dtype of a `Struct` of
//!   no field and an `Array` of width 0;
//! - the column alone, in a `List`, in an `Array` and as the field of a `Struct`;
//! - the table of three rows, and that of none;
//! - the writer: with no option, and with one option changed, for each option that the entry
//!   offers: each word of `compression`, each Boolean at other than its default, each integer at 1
//!   and a `metadata`.
//!
//! `writer-sink-parquet-options` crosses the table of three rows, that of none, and that of no
//! column with three rows and with none, with each writer: each word of `compression` with each
//! level at the edges of each range and of `Int32`, each value of each Boolean, each size at its
//! edges, `metadata` with each key that a rule or Polars treats apart, several options together and
//! each form of a relative or absolute path inside the folder of the cell.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: a path that leaves
//! the folder of the run, a folder of the path that does not exist, since the builder writes into a
//! file that the caller opens, the dtype `Object`, which Polars writes to no file, and the
//! parameters that `sink_parquet` holds, each refused for any argument.
//!
//! Each cell writes in a folder of its own that the harness made, inside `CARGO_TARGET_TMPDIR`,
//! and the guard of [`write_size`] counts the bytes of its file and of its level before Polars is
//! asked of it.

use std::fs::{self, File};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use dageist_catalog::choices::PARQUET_COMPRESSION;
use dageist_catalog::{DefaultValue, Kind as ParameterKind, ValueType};
use dageist_editor::document::writer_file;
use dageist_engine_contract::{Call, NamedArgument, Value};
use dageist_fuzz::grid::{self, Choices, Grid, Judged, Known, Pattern};
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::files::{self, Folder, OUTSIDE};
use dageist_polars_fuzz::{ask, panics, parity, write_size};
use polars::datatypes::extension::get_extension_type_or_generic;
use polars::io::SerReader;
use polars::io::parquet::write::{
    KeyValueMetadata, ParquetCompression, ParquetWriteOptions, StatisticsOptions,
};
use polars::lazy::dsl::{FileWriteFormat, SinkDestination, SinkTarget, UnifiedSinkArgs};
use polars::polars_utils::compression::{BrotliLevel, GzipLevel, ZstdLevel};
use polars::prelude::{
    DataFrame, DataType, IntoLazy, IntoSeries, LazyFrame, ListChunked, NamedFrom, ParquetReader,
    ParquetWriter, PlRefPath, Series, StructChunked, df,
};

/// The level edges: each side of each range of a codec, of `UInt8` and of `Int32`.
const LEVELS: [i64; 18] = [
    i32::MIN as i64 - 1,
    i32::MIN as i64,
    -256,
    -247,
    -1,
    0,
    1,
    9,
    10,
    11,
    12,
    22,
    23,
    255,
    256,
    265,
    i32::MAX as i64,
    i32::MAX as i64 + 1,
];

/// The sizes of a row group or a data page at each side of 0 and of the edge of `UInt32`.
const SIZES: [i64; 7] = [-1, 0, 1, 2, u32::MAX as i64, 1 << 32, i64::MAX];

/// What a side of a cell says.
#[derive(Debug, Clone)]
pub(super) enum Said {
    /// Refused before the writer is built: by a rule of the walk, or by Python's conversions as
    /// the harness writes them.
    Refused(String),
    /// Refused after that: by the open of the file, by the builder of the adapter or by Polars as
    /// it plans or writes.
    Later(String),
    Panicked(String),
    Written(Vec<u8>),
}

#[derive(Debug, Clone)]
pub(super) enum Wrote {
    BothAllow,
    BothRefuse,
    DageistRefusesOnly(String),
    PolarsRefusesOnly(String),
    /// Both write, and other bytes or another table.
    Differ(String),
    /// Both write the same bytes, and they do not read back.
    Unread(String),
    PolarsPanicked(String),
    Unbuildable(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    BothAllow,
    BothRefuse,
    DageistRefusesOnly,
    PolarsRefusesOnly,
    Differ,
    Unread,
    PolarsPanicked,
    Unbuildable,
}

impl grid::Kind for Kind {
    const ALL: &'static [Self] = &[
        Self::BothAllow,
        Self::BothRefuse,
        Self::DageistRefusesOnly,
        Self::PolarsRefusesOnly,
        Self::Differ,
        Self::Unread,
        Self::PolarsPanicked,
        Self::Unbuildable,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::BothAllow => "both allow",
            Self::BothRefuse => "both refuse",
            Self::DageistRefusesOnly => "dageist refuses only",
            Self::PolarsRefusesOnly => "the walk allows, Polars refuses",
            Self::Differ => "the answers differ",
            Self::Unread => "written and not read back",
            Self::PolarsPanicked => "Polars panicked",
            Self::Unbuildable => "unbuildable",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::BothAllow | Self::BothRefuse)
    }

    fn is_judged(self) -> bool {
        self != Self::Unbuildable
    }
}

impl grid::Outcome for Wrote {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        match self {
            Self::BothAllow => Kind::BothAllow,
            Self::BothRefuse => Kind::BothRefuse,
            Self::DageistRefusesOnly(_) => Kind::DageistRefusesOnly,
            Self::PolarsRefusesOnly(_) => Kind::PolarsRefusesOnly,
            Self::Differ(_) => Kind::Differ,
            Self::Unread(_) => Kind::Unread,
            Self::PolarsPanicked(_) => Kind::PolarsPanicked,
            Self::Unbuildable(_) => Kind::Unbuildable,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::BothAllow | Self::BothRefuse => String::new(),
            Self::DageistRefusesOnly(words) => format!("dageist: {words}"),
            Self::PolarsRefusesOnly(words)
            | Self::Differ(words)
            | Self::Unread(words)
            | Self::Unbuildable(words) => words.clone(),
            Self::PolarsPanicked(words) => format!("Polars panicked: {words}"),
        }
    }
}

/// What reading a written file gives, against the table that the writer writes.
pub(super) enum Read {
    /// The table: its names, dtypes and values.
    Table,
    /// Another table, in words.
    Another(String),
    /// No table, in the words of why Polars does not read it.
    Unread(String),
}

/// How the files of one format are written apart from the builder, and read.
#[derive(Clone, Copy)]
pub(super) struct Format {
    /// The write of the table to the path as Python's method plans it with the arguments of the
    /// writer, which the harness writes apart from the builder of the adapter.
    pub(super) python_write: fn(&Call, &DataFrame, &Path) -> Result<LazyFrame, String>,
    /// What reading the bytes of a written file gives against the table.
    pub(super) read_back: fn(&[u8], &Call, &DataFrame) -> Read,
}

/// The schema and the rows of the file of `bytes`, or why Polars does not read it.
fn read(bytes: &[u8]) -> Result<DataFrame, String> {
    let bytes = bytes.to_vec();
    panics::watch(|| {
        ParquetReader::new(Cursor::new(bytes.clone()))
            .finish()
            .map_err(|error| ask::first_line(&error.to_string()))
    })
    .unwrap_or_else(|panic| Err(format!("the read panics: {}", panic.message())))
}

/// Whether `read` is `table`: the same names and dtypes in the same order, and the same values.
pub(super) fn is_the_table(read: &DataFrame, table: &DataFrame) -> bool {
    read.schema() == table.schema() && read.equals_missing(table)
}

/// What reading the Parquet file of `bytes` gives against `table`.
fn read_parquet(bytes: &[u8], _: &Call, table: &DataFrame) -> Read {
    match read(bytes) {
        Ok(read) if is_the_table(&read, table) => Read::Table,
        Ok(read) => Read::Another(format!("{:?} and {read}", read.schema())),
        Err(words) => Read::Unread(words),
    }
}

/// The Parquet format.
const PARQUET: Format = Format {
    python_write,
    read_back: read_parquet,
};

/// What becomes of a file that Polars writes and dageist refuses, in words.
fn read_back(read: Read) -> String {
    match read {
        Read::Table => "it reads back".to_owned(),
        Read::Another(_) => "it reads back another table".to_owned(),
        Read::Unread(words) => format!("the read fails: {words}"),
    }
}

/// The verdict of a cell of the two sides of a write, whose written file `read` reads.
fn compared(dageist: Said, polars: Said, read: impl Fn(&[u8]) -> Read) -> Wrote {
    match (dageist, polars) {
        (Said::Panicked(words), _) => Wrote::PolarsPanicked(format!("in the engine: {words}")),
        (Said::Refused(words) | Said::Later(words), Said::Panicked(panic)) => {
            Wrote::PolarsPanicked(format!("{panic}; dageist refuses: {words}"))
        }
        (_, Said::Panicked(words)) => Wrote::PolarsPanicked(words),
        (Said::Refused(_), Said::Refused(_) | Said::Later(_)) => Wrote::BothRefuse,
        (Said::Refused(words), Said::Written(theirs)) => Wrote::DageistRefusesOnly(format!(
            "{words}; Polars writes it, and {}",
            read_back(read(&theirs))
        )),
        // The walk allows the writer from here on.
        (Said::Later(words), Said::Refused(theirs) | Said::Later(theirs)) => {
            Wrote::PolarsRefusesOnly(format!("{words}; Polars: {theirs}"))
        }
        (Said::Later(words), Said::Written(theirs)) => Wrote::DageistRefusesOnly(format!(
            "{words}; Polars writes it, and {}",
            read_back(read(&theirs))
        )),
        (Said::Written(_), Said::Refused(words) | Said::Later(words)) => {
            Wrote::PolarsRefusesOnly(format!("the engine writes it; Polars: {words}"))
        }
        (Said::Written(ours), Said::Written(theirs)) => {
            if ours != theirs {
                return Wrote::Differ(format!(
                    "other bytes: {} and Polars writes {}",
                    ours.len(),
                    theirs.len()
                ));
            }
            match read(&ours) {
                Read::Table => Wrote::BothAllow,
                Read::Another(words) => {
                    Wrote::Unread(format!("it reads back another table: {words}"))
                }
                Read::Unread(words) => Wrote::Unread(words),
            }
        }
    }
}

/// The file that the engine writes of `table` by `writer` in `side`, the folder of its side of the
/// cell, which the writer judges as that of the workspace.
fn dageist_says(folder: &Folder, side: &Path, writer: &Call, table: &DataFrame) -> Said {
    let schema = from_polars_schema(table.schema());
    let path = match writer_file(writer, Some(&schema), Some(side)) {
        Ok(path) => path,
        Err(refusal) => return Said::Refused(refusal.to_string()),
    };
    if !folder.holds(&path) {
        return Said::Refused(OUTSIDE.to_owned());
    }
    let later =
        |stage: &str, error: &str| Said::Later(format!("{stage}: {}", ask::first_line(error)));
    let file = match File::create(&path) {
        Ok(file) => file,
        Err(error) => return later("the file is not opened", &error.to_string()),
    };
    let plan = match dageist_polars::write_plan(writer, table.clone().lazy(), file) {
        Ok(plan) => plan,
        Err(error) => return later("the builder refuses", &error.to_string()),
    };
    match plan.collect() {
        Ok(_) => Said::Written(fs::read(&path).expect("the written file")),
        Err(error) => later("the write is refused", &error.to_string()),
    }
}

/// The file that Polars writes of `table` by `writer` at the path that the writer names, read as
/// Python reads it from the folder `side`.
fn polars_says(format: Format, side: &Path, writer: &Call, table: &DataFrame) -> Said {
    let Some(Value::Path(text)) = writer.argument("path") else {
        return Said::Refused("no path".to_owned());
    };
    // Python reads a relative path from the current folder, which the harness stands in as `side`,
    // and an empty one as no file.
    let path = if text.is_empty() {
        PathBuf::new()
    } else {
        side.join(text)
    };
    let plan = match (format.python_write)(writer, table, &path) {
        Ok(plan) => plan,
        Err(words) => return Said::Refused(words),
    };
    match plan.collect() {
        Ok(_) => Said::Written(fs::read(&path).expect("the written file")),
        Err(error) => Said::Later(ask::first_line(&error.to_string())),
    }
}

/// The write of `table` to `path` as Python's `sink_parquet` plans it with the arguments of
/// `writer`, which the harness writes apart from the builder of the adapter.
fn python_write(writer: &Call, table: &DataFrame, path: &Path) -> Result<LazyFrame, String> {
    // A Boolean of the writer, of which Python refuses `None`.
    let flag = |name: &str, default: bool| match writer.argument(name) {
        None => Ok(default),
        Some(Value::Boolean(Some(flag))) => Ok(*flag),
        _ => Err(format!("{name} is no bool")),
    };
    // A size that the binding takes as an unsigned integer.
    let size = |name: &str| match writer.argument(name) {
        None => Ok(None),
        Some(Value::Integer(size)) => usize::try_from(*size)
            .map(Some)
            .map_err(|_| format!("{name} is out of range for its unsigned type")),
        _ => Err(format!("{name} is no integer")),
    };
    // The wrapper gives the binding a dict of the statistics for a Boolean.
    let written_statistics = flag("statistics", true)?;
    let mut statistics = StatisticsOptions::empty();
    statistics.min_value = written_statistics;
    statistics.max_value = written_statistics;
    statistics.null_count = written_statistics;
    let level = match writer.argument("compression_level") {
        None => None,
        Some(Value::Integer(level)) => {
            Some(i32::try_from(*level).map_err(|_| "compression_level is no i32".to_owned())?)
        }
        _ => return Err("compression_level is no integer".to_owned()),
    };
    let word = match writer.argument("compression") {
        None => "zstd",
        Some(Value::Choice(word)) => word.as_str(),
        _ => return Err("compression is no str".to_owned()),
    };
    let failed = |error: polars::error::PolarsError| ask::first_line(&error.to_string());
    let compression = match word {
        "uncompressed" => ParquetCompression::Uncompressed,
        "snappy" => ParquetCompression::Snappy,
        "lz4" => ParquetCompression::Lz4Raw,
        "gzip" => ParquetCompression::Gzip(
            level
                .map(|level| GzipLevel::try_new(level as u8).map_err(failed))
                .transpose()?,
        ),
        "brotli" => ParquetCompression::Brotli(
            level
                .map(|level| BrotliLevel::try_new(level as u32).map_err(failed))
                .transpose()?,
        ),
        "zstd" => ParquetCompression::Zstd(
            level
                .map(|level| ZstdLevel::try_new(level).map_err(failed))
                .transpose()?,
        ),
        other => return Err(format!("no compression {other}")),
    };
    let row_group_size = size("row_group_size")?;
    let data_page_size = size("data_page_size")?;
    // A Python `dict` keeps the place of a key's first entry and the value of its last, and the
    // wrapper gives an empty one as none.
    let mut entries: Vec<(String, String)> = Vec::new();
    if let Some(Value::Pairs(pairs)) = writer.argument("metadata") {
        for (key, value) in pairs {
            let (Value::String(key), Value::String(value)) = (key, value) else {
                return Err("metadata is no dict of strings".to_owned());
            };
            match entries.iter_mut().find(|(held, _)| held == key) {
                Some(entry) => entry.1.clone_from(value),
                None => entries.push((key.clone(), value.clone())),
            }
        }
    }
    let options = ParquetWriteOptions {
        compression,
        statistics,
        row_group_size,
        data_page_size,
        key_value_metadata: (!entries.is_empty()).then(|| KeyValueMetadata::from_static(entries)),
        arrow_schema: None,
        compat_level: None,
        encryption: None,
    };
    let sink_args = UnifiedSinkArgs {
        mkdir: flag("mkdir", false)?,
        maintain_order: flag("maintain_order", true)?,
        ..UnifiedSinkArgs::default()
    };
    let target = SinkTarget::Path(PlRefPath::try_from_path(path).map_err(failed)?);
    table
        .clone()
        .lazy()
        .sink(
            SinkDestination::File { target },
            FileWriteFormat::Parquet(Arc::new(options)),
            sink_args,
        )
        .map_err(failed)
}

/// `writer` with its path placed in `side`, the folder of a side of a cell, where its text names
/// that folder as `{side}`.
fn placed(writer: &Call, side: &Path) -> Call {
    let arguments = writer
        .arguments()
        .iter()
        .map(|given| match (given.parameter(), given.value()) {
            ("path", Value::Path(text)) => {
                let text = text.replace("{side}", side.to_str().expect("a UTF-8 folder"));
                NamedArgument::new("path", Value::Path(text))
            }
            _ => given.clone(),
        })
        .collect();
    Call::from_parts(writer.entry_id().to_owned(), arguments)
}

/// Judges the cell of `writer` on `table`, written as `format` says, in a folder of its own that
/// the harness made inside `folder`, whose other files stay apart. The folders that the path of a
/// form reads through are made in each side. Of the cells whose level of compression reserves
/// much memory, one runs at a time.
pub(super) fn judge_cell(
    format: Format,
    folder: &Folder,
    number: usize,
    writer: &Call,
    table: &DataFrame,
) -> Wrote {
    static ONE_LARGE_LEVEL: Mutex<()> = Mutex::new(());
    if write_size::writes_too_much(writer, table) {
        return Wrote::Unbuildable(write_size::HELD_BACK.to_owned());
    }
    let _turn = write_size::runs_one_at_a_time(writer).then(|| {
        ONE_LARGE_LEVEL
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    });
    let cell = folder.path().join(number.to_string());
    let [ours, theirs] = ["dageist", "polars"].map(|side| {
        let side = cell.join(side);
        fs::create_dir_all(side.join("x")).expect("a folder of the cell");
        side
    });
    let (our_writer, their_writer) = (placed(writer, &ours), placed(writer, &theirs));
    if let Some(Value::Path(text)) = their_writer.argument("path")
        && !text.is_empty()
        && !folder.holds(&theirs.join(text))
    {
        return Wrote::Unbuildable(OUTSIDE.to_owned());
    }
    let dageist = panics::watch(|| dageist_says(folder, &ours, &our_writer, table))
        .unwrap_or_else(|panic| Said::Panicked(panic.message().to_owned()));
    let polars = panics::watch(|| polars_says(format, &theirs, &their_writer, table))
        .unwrap_or_else(|panic| Said::Panicked(panic.message().to_owned()));
    let outcome = compared(dageist, polars, |bytes| {
        (format.read_back)(bytes, writer, table)
    });
    let _ = fs::remove_dir_all(&cell);
    outcome
}

/// The writer of `entry` of `path` with `arguments` beside it.
pub(super) fn writer_of(entry: &str, path: &str, arguments: Vec<(&'static str, Value)>) -> Call {
    let path = NamedArgument::new("path", Value::Path(path.to_owned()));
    let given = arguments
        .into_iter()
        .map(|(name, value)| NamedArgument::new(name, value));
    Call::from_parts(
        entry.to_owned(),
        std::iter::once(path).chain(given).collect(),
    )
}

/// The writer of a Parquet file of `path` with `arguments` beside it.
fn writer(path: &str, arguments: Vec<(&'static str, Value)>) -> Call {
    writer_of("LazyFrame.sink_parquet", path, arguments)
}

/// The absolute path of the file in the folder of a side.
const ABSOLUTE: &str = "{side}/out.parquet";

/// How a column stands in a table.
#[derive(Debug, Clone, Copy)]
pub(super) enum Wrap {
    Alone,
    List,
    Array,
    Struct,
}

/// `column` as `wrap` holds it: each value alone, or in a `List` or an `Array` of one value of its
/// own, or as the field `x` of a `Struct`.
fn wrapped(column: &Series, wrap: Wrap) -> Result<Series, String> {
    let failed = |error: polars::error::PolarsError| ask::first_line(&error.to_string());
    let value =
        |at: usize| column.slice((i64::try_from(at).expect("a place in three rows"), 1_usize));
    // Polars collects no list of an extension dtype of `Binary` from its values, so the lists of an
    // extension dtype are those that `implode` makes of each value.
    let lists = || -> Result<Series, String> {
        let lists = if matches!(column.dtype(), DataType::Extension(..)) {
            let mut imploded = (0..column.len()).map(|at| value(at).implode().map_err(failed));
            let mut lists = imploded.next().expect("a column of a row")?;
            for one in imploded {
                lists.append(&one?).map_err(failed)?;
            }
            lists
        } else {
            (0..column.len())
                .map(|at| Some(value(at)))
                .collect::<ListChunked>()
        };
        Ok(lists.into_series().with_name(column.name().clone()))
    };
    match wrap {
        Wrap::Alone => Ok(column.clone()),
        Wrap::List => lists(),
        Wrap::Array => lists()?
            .cast(&DataType::Array(Box::new(column.dtype().clone()), 1))
            .map_err(failed),
        Wrap::Struct => StructChunked::from_series(
            column.name().clone(),
            column.len(),
            [column.clone().with_name("x".into())].iter(),
        )
        .map(IntoSeries::into_series)
        .map_err(failed),
    }
}

/// The table of a cell of the dtypes: the column as it is wrapped, with its three rows or none.
pub(super) fn table_of(column: &Series, wrap: Wrap, rows: usize) -> Result<DataFrame, String> {
    let column = wrapped(column, wrap)?;
    let column = column.slice((0_i64, rows));
    DataFrame::new(column.len(), vec![column.into()]).map_err(|error| error.to_string())
}

/// The label of the column of [`map_of_an_empty_struct`].
pub(super) const MAP_OF_AN_EMPTY_STRUCT: &str = "map of a struct of no field";

/// The label of the column of an extension dtype of a `Struct` of no field.
pub(super) const EXTENSION_OF_AN_EMPTY_STRUCT: &str = "extension of a struct of no field";

/// A `Map` of strings to a `Struct` of no field, of one entry, a null and one entry.
fn map_of_an_empty_struct() -> Series {
    let keys = Series::new("key".into(), ["a"]);
    let values = StructChunked::from_series("value".into(), 1, [].iter())
        .expect("a struct of no field")
        .into_series();
    let entry = StructChunked::from_series("".into(), 1, [keys, values].iter())
        .expect("a key and a value")
        .into_series();
    let mut entries = polars::chunked_array::builder::get_list_builder(
        entry.dtype(),
        3,
        3,
        "map of a struct of no field".into(),
    );
    entries.append_series(&entry).expect("an entry");
    entries.append_null();
    entries.append_series(&entry).expect("an entry");
    entries
        .finish()
        .into_series()
        .cast(&DataType::Map(
            Box::new(DataType::String),
            Box::new(DataType::Struct(Vec::new())),
        ))
        .expect("a list of entries as a map")
}

pub(super) fn columns() -> Choices<Series> {
    let mut columns: Vec<(String, Series)> = files::every_dtype()
        .columns()
        .iter()
        .map(|column| {
            let series = column.as_materialized_series().clone();
            (format!("{} {}", series.name(), series.dtype()), series)
        })
        .collect();
    let lists = Series::new(
        "array of width 0".into(),
        [
            Series::new_empty("".into(), &DataType::Int64),
            Series::new_empty("".into(), &DataType::Int64),
            Series::new_empty("".into(), &DataType::Int64),
        ],
    );
    columns.push((
        "array of width 0".to_owned(),
        lists
            .cast(&DataType::Array(Box::new(DataType::Int64), 0))
            .expect("an Array of width 0"),
    ));
    columns.push((MAP_OF_AN_EMPTY_STRUCT.to_owned(), map_of_an_empty_struct()));
    let extension =
        get_extension_type_or_generic("dageist.example", &DataType::Struct(Vec::new()), None);
    let empty = StructChunked::from_series("extension".into(), 3, [].iter())
        .expect("a struct of no field")
        .into_series();
    columns.push((
        EXTENSION_OF_AN_EMPTY_STRUCT.to_owned(),
        empty.into_extension(extension),
    ));
    Choices::of("column", columns).leave_out(
        "an `Object` column",
        "Polars writes no file of `Object`, and no document makes one",
    )
}

pub(super) fn wraps() -> Choices<Wrap> {
    Choices::of(
        "wrap",
        [
            ("alone", Wrap::Alone),
            ("in a List", Wrap::List),
            ("in an Array", Wrap::Array),
            ("in a Struct", Wrap::Struct),
        ],
    )
}

pub(super) fn rows() -> Choices<usize> {
    Choices::of("rows", [("three rows", 3_usize), ("no row", 0)])
}

/// The writers of the dtypes of `entry`, each of `path`: that of no option, and those that change
/// one option that the entry offers: each word of a choice, a Boolean at other than its default,
/// an integer at 1 and a `dict` of one entry. An option of another kind stops the grid until it
/// has a changed value.
pub(super) fn changed_writers(id: &'static str, path: &str) -> Choices<Call> {
    let entry = dageist_catalog::entry(id).expect("the writer entry");
    let mut writers = vec![("no option".to_owned(), writer_of(id, path, Vec::new()))];
    for parameter in entry.parameters() {
        let name = parameter.name();
        let changed: Vec<(String, Value)> = match (parameter.kind(), parameter.default().value()) {
            // The writer of each cell names its path. A path of another name stops the grid.
            (ParameterKind::Path, _) if name == "path" => Vec::new(),
            (ParameterKind::Held(_), _) => Vec::new(),
            (ParameterKind::Choice(words), _) => words
                .iter()
                .map(|&word| (word.to_owned(), Value::Choice(word.to_owned())))
                .collect(),
            (ParameterKind::Boolean, DefaultValue::Boolean(default)) => vec![(
                if default { "False" } else { "True" }.to_owned(),
                Value::Boolean(Some(!default)),
            )],
            (ParameterKind::Value(ValueType::Integer), _) => {
                vec![("1".to_owned(), Value::Integer(1))]
            }
            (ParameterKind::Pairs(..), _) => vec![("{k: v}".to_owned(), pairs(&[("k", "v")]))],
            (kind, default) => panic!("no changed value of `{name}`: {kind:?}, {default:?}"),
        };
        for (label, value) in changed {
            writers.push((
                format!("{name}={label}"),
                writer_of(id, path, vec![(name, value)]),
            ));
        }
    }
    Choices::of("writer", writers)
}

#[derive(Default)]
struct Dtypes {
    column: Option<Series>,
    wrap: Option<Wrap>,
    rows: Option<usize>,
    writer: Option<Call>,
}

/// The lines of the dtypes.
fn known_of_the_dtypes() -> Vec<Known<Kind>> {
    let inside = |column: &str, reason| {
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("column", column),
            reason,
        )
        .saying("Unable to write struct type with no child field")
    };
    let mut lines = vec![
        inside(
            MAP_OF_AN_EMPTY_STRUCT,
            "the dtype that the contract gives a `Map` holds no inner dtype, so the walk cannot \
             tell that it holds a `Struct` with no field, which Polars refuses as it writes",
        ),
        inside(
            EXTENSION_OF_AN_EMPTY_STRUCT,
            "the dtype that the contract gives an extension dtype holds no inner dtype, so the \
             walk cannot tell that it holds a `Struct` with no field, which Polars refuses as it \
             writes",
        ),
    ];
    // A debug build of Polars asserts the dtypes that it reads a Parquet file as, and a
    // `Float16` column of a file with rows trips the assertion. A release build reads it back.
    if cfg!(debug_assertions) {
        lines.push(
            Known::new(
                Kind::Unread,
                Pattern::new()
                    .contains_one_of("column", ["f16"])
                    .is("rows", "three rows"),
                "both write the same file of a `Float16`, and a debug build of Polars panics as it \
                 reads it, on an assertion of the dtypes of the file \
                 (`polars-io`, `parquet/read/read_impl.rs`); a release build reads it back (#292)",
            )
            .saying("the read panics: internal error: entered unreachable code"),
        );
    }
    lines
}

#[test]
fn every_dtype_that_sink_parquet_writes_is_what_polars_writes() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "writer-sink-parquet-dtypes",
    )
    .expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Dtypes>::new("writer-sink-parquet-dtypes")
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(wraps(), |point, wrap| point.wrap = Some(*wrap))
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(
            changed_writers("LazyFrame.sink_parquet", ABSOLUTE),
            |point, writer| {
                point.writer = Some(writer.clone());
            },
        )
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let wrap = point.wrap.expect("a wrap");
            let rows = point.rows.expect("rows");
            let call = point.writer.as_ref().expect("a writer");
            let outcome = match table_of(column, wrap, rows) {
                Ok(table) => {
                    let number = numbers.fetch_add(1, Ordering::Relaxed);
                    judge_cell(PARQUET, &folder, number, call, &table)
                }
                Err(words) => Wrote::Unbuildable(words),
            };
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_dtypes(), 400);
}

/// The table of the options: a column of each of a few dtypes, among them a nested one.
static OPTIONS_TABLE: LazyLock<DataFrame> = LazyLock::new(|| {
    let lists = Series::new(
        "l".into(),
        [
            Series::new("".into(), [1_i64, 2]),
            Series::new_empty("".into(), &DataType::Int64),
            Series::new("".into(), [3_i64]),
        ],
    );
    let structs = StructChunked::from_series(
        "st".into(),
        3,
        [Series::new("x".into(), [Some(1_i64), None, Some(3)])].iter(),
    )
    .expect("a struct")
    .into_series();
    let mut table = df!(
        "n" => [Some(3_i64), None, Some(1)],
        "s" => [Some("c"), Some("a"), None],
        "f" => [Some(f64::NAN), None, Some(1.5)],
    )
    .expect("columns of three rows");
    table.with_column(lists.into()).expect("a list column");
    table.with_column(structs.into()).expect("a struct column");
    table
});

/// The value of `ARROW:schema` of a file that Polars writes of a table of one `String` column.
static ANOTHER_SCHEMA: LazyLock<String> = LazyLock::new(|| {
    let mut bytes = Vec::new();
    ParquetWriter::new(&mut bytes)
        .finish(&mut df!("other" => ["x", "y"]).expect("a column of two rows"))
        .expect("a file of a table of two rows");
    let metadata = ParquetReader::new(Cursor::new(bytes))
        .get_metadata()
        .expect("the metadata of the file")
        .clone();
    metadata
        .key_value_metadata()
        .iter()
        .flatten()
        .find(|entry| entry.key == "ARROW:schema")
        .and_then(|entry| entry.value.clone())
        .expect("a file of Polars holds its schema")
});

pub(super) fn pairs(entries: &[(&str, &str)]) -> Value {
    Value::Pairs(
        entries
            .iter()
            .map(|(key, value)| {
                (
                    Value::String((*key).to_owned()),
                    Value::String((*value).to_owned()),
                )
            })
            .collect(),
    )
}

/// Each writer of the options, by its label.
fn writers() -> Vec<(String, Call)> {
    let word = |word: &str| ("compression", Value::Choice(word.to_owned()));
    let level = |level: i64| ("compression_level", Value::Integer(level));
    let absolute = |arguments| writer(ABSOLUTE, arguments);
    let mut writers = vec![("no option".to_owned(), absolute(Vec::new()))];
    for &codec in PARQUET_COMPRESSION {
        writers.push((format!("compression={codec}"), absolute(vec![word(codec)])));
        for at in LEVELS {
            writers.push((
                format!("compression={codec}, compression_level={at}"),
                absolute(vec![word(codec), level(at)]),
            ));
        }
    }
    for at in [0, 1, 22, 23] {
        writers.push((format!("compression_level={at}"), absolute(vec![level(at)])));
    }
    let entry = dageist_catalog::entry("LazyFrame.sink_parquet").expect("the writer entry");
    let of_kind = |kind| {
        entry
            .parameters()
            .iter()
            .filter(move |parameter| parameter.kind() == kind)
            .map(|parameter| parameter.name())
    };
    for flag in of_kind(ParameterKind::Boolean) {
        for (label, value) in [("True", Some(true)), ("False", Some(false)), ("None", None)] {
            writers.push((
                format!("{flag}={label}"),
                absolute(vec![(flag, Value::Boolean(value))]),
            ));
        }
    }
    let sizes = of_kind(ParameterKind::Value(ValueType::Integer))
        .filter(|parameter| *parameter != "compression_level");
    for parameter in sizes {
        for size in SIZES {
            writers.push((
                format!("{parameter}={size}"),
                absolute(vec![(parameter, Value::Integer(size))]),
            ));
        }
    }
    let another = ANOTHER_SCHEMA.as_str();
    for (label, entries) in [
        ("{}", vec![]),
        ("{k: v}", vec![("k", "v")]),
        ("{\"\": \"\"}", vec![("", "")]),
        ("{geo: x}", vec![("geo", "x")]),
        ("{pandas: x}", vec![("pandas", "x")]),
        ("{arrow:schema: x}", vec![("arrow:schema", "x")]),
        ("{ARROW:schema: \"\"}", vec![("ARROW:schema", "")]),
        ("{ARROW:schema: abc}", vec![("ARROW:schema", "abc")]),
        (
            "{ARROW:schema: another table's}",
            vec![("ARROW:schema", another)],
        ),
        ("{k: 1, k: 2}", vec![("k", "1"), ("k", "2")]),
    ] {
        writers.push((
            format!("metadata={label}"),
            absolute(vec![("metadata", pairs(&entries))]),
        ));
    }
    writers.push((
        "several options".to_owned(),
        absolute(vec![
            word("gzip"),
            level(9),
            ("row_group_size", Value::Integer(1)),
            ("statistics", Value::Boolean(Some(false))),
            ("maintain_order", Value::Boolean(Some(false))),
            ("metadata", pairs(&[("k", "v"), ("pandas", "x")])),
        ]),
    ));
    for (label, path) in [
        ("a relative path", "out.parquet"),
        ("a relative path into a folder", "x/out.parquet"),
        ("a `.` part", "./out.parquet"),
        ("an empty part", "x//out.parquet"),
        ("a `..` part", "x/../out.parquet"),
        ("pattern characters", "out*?[1].parquet"),
        ("an empty path", ""),
    ] {
        writers.push((format!("path: {label}"), writer(path, Vec::new())));
    }
    writers
}

fn calls() -> Choices<Call> {
    Choices::of("writer", writers())
        .leave_out(
            "a path that leaves the folder, such as `~/a.parquet` or a URL",
            "the harness writes in the folders that it made alone; the catalogue's and the \
             editor's tests hold the rules of such a path",
        )
        .leave_out(
            "a folder of the path that does not exist",
            "the builder writes into a file that the caller opens, so the folder is the \
             caller's to make; the harness makes the folders that its paths read through",
        )
        .leave_out(
            "`storage_options`, `credential_provider`, `sync_on_close`, `arrow_schema`, \
             `encryption`, `lazy`, `engine`, `optimizations` and `sinked_paths_callback`",
            "each stays at its default, and the catalogue's tests hold that each argument of one \
             is refused",
        )
        .leave_out(
            "`statistics` as `\"full\"` or a dict",
            "dageist does not offer the forms, and the catalogue's tests hold that each is refused",
        )
}

pub(super) fn tables() -> Choices<DataFrame> {
    let table = OPTIONS_TABLE.clone();
    Choices::of(
        "table",
        [
            ("three rows", table.clone()),
            ("no row", table.clear()),
            (
                "no column, three rows",
                DataFrame::new(3, Vec::new()).expect("no column"),
            ),
            ("no column, no row", DataFrame::empty()),
        ],
    )
}

#[derive(Default)]
struct Options {
    table: Option<DataFrame>,
    writer: Option<Call>,
}

/// The lines of the options.
fn known_of_the_options() -> Vec<Known<Kind>> {
    let level = |at: i64| format!("compression=gzip, compression_level={at}");
    let mut lines =
        vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "writer",
                ["statistics=None", "maintain_order=None", "mkdir=None"],
            ),
            "Python refuses `None` for each of these: `maintain_order` and `mkdir` take a `bool`, \
             and `statistics` takes a `bool`, a `str` or a `dict`; no rule judges a `None` of a \
             Boolean, so the walk allows the writer, and the builder refuses it, as for a reader",
        )
        .saying("the builder refuses"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().one_of("writer", [-2_147_483_648, -256, -247, 256, 265].map(level)),
            "Python casts the level of `gzip` to a `u8`, so that a level outside `0..=9` whose \
             last byte is inside it is written as that byte, such as `256` as `0`; dageist \
             refuses the level (#292)",
        )
        .saying("`compression_level` must be"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().one_of(
                "writer",
                ["metadata={ARROW:schema: \"\"}", "metadata={ARROW:schema: abc}"],
            ),
            "Polars writes the key `ARROW:schema` as it is given and reads the schema of the file \
             from it, so that a value that is no schema makes a file that Polars does not read, \
             and an empty value panics it; dageist refuses the key (#292)",
        )
        .saying("Polars writes it, and the read fails"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().is("writer", "metadata={ARROW:schema: another table's}"),
            "dageist refuses the key `ARROW:schema` whatever its value, and Polars reads this \
             file back, whose value is the schema of another table",
        )
        .saying("must hold no key `ARROW:schema`"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().is("writer", "metadata={k: 1, k: 2}"),
            "a Python `dict` holds a key once, so Python cannot pass a key twice; Polars, asked \
             of the `dict` that keeps the last value, writes the file",
        )
        .saying("must name each key once"),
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
    ];
    lines.push(
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of(
                "writer",
                [
                    "row_group_size=4294967296",
                    "row_group_size=9223372036854775807",
                ],
            ),
            "Polars' Parquet writer converts `row_group_size` to its row index of 32 bits and \
             panics where it does not fit, on a table with no row too; the rule refuses it \
             before (#292)",
        )
        .saying("dageist refuses: the writer, row_group_size"),
    );
    lines
}

#[test]
fn every_option_of_sink_parquet_is_what_polars_writes() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "writer-sink-parquet-options",
    )
    .expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Options>::new("writer-sink-parquet-options")
        .axis(tables(), |point, table| {
            point.table = Some(table.clone());
        })
        .axis(calls(), |point, writer| point.writer = Some(writer.clone()))
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let call = point.writer.as_ref().expect("a writer");
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(PARQUET, &folder, number, call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_options(), 400);
}
