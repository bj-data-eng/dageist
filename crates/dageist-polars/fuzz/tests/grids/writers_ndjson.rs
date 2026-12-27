//! The grids of this file hold `LazyFrame.sink_ndjson` to Polars, on the harness of
//! [`writers`](super::writers). The harness writes the same table to a path of its own, as
//! Python's `sink_ndjson` writes to a path, and reads each argument as Python's wrapper and
//! binding read it, apart from the builder. The two agree where both refuse, or both write the
//! same bytes and the file reads back as the table. A file sink runs in one of Polars' engines,
//! the streaming engine, so no grid has an axis of engines.
//!
//! A file of JSON lines holds no dtype. The harness reads a written file with the dtype of each
//! column of the table. Polars' reader of JSON lines reads no value of a `Decimal`, a `Duration`,
//! a `Time` or a `Binary`, so it reads each of these as `String`, at any depth, and the harness
//! compares such a column by its nulls alone. The values of these dtypes are compared as text,
//! against the file that Polars writes, and the value tests of the adapter hold that text by hand.
//!
//! - `writer-sink-ndjson-dtypes`: each column of every dtype of Python but `Object`, with a `Map`
//!   and an extension dtype of a `Binary`, alone, in a `List`, in an `Array` and as the field of a
//!   `Struct`, on three rows and none, with no option and with each option but `path` changed.
//! - `writer-sink-ndjson-options`: a table of several dtypes, with rows and none, and a table of no
//!   column, with each level of each codec at its edges, each value of each Boolean, each ending of
//!   the path against each `compression` and each form of a relative or absolute path inside the
//!   folder of the cell.
//! - `writer-sink-ndjson-values`: the values that decide what Polars writes: a `Date`, a `Datetime`
//!   and a `Duration` at the ends of their ranges, a naive `Datetime` at each side of the years
//!   0000 and 9999, a time-zone-aware `Datetime` whose offset has seconds or whose local time is
//!   outside the calendar that Polars formats by, a `UInt128` at each side of 2^127, `NaN`, the
//!   infinities and a `Float32` that Polars' reader rounds twice, alone, in a `List`, in an `Array`
//!   and as the field of a `Struct`, with no option and with `gzip`.
//!
//! What the axes leave out, and why, each on its axis and named in the tally. Each cell writes in
//! a folder of its own that the harness made, inside `CARGO_TARGET_TMPDIR`, and the guard of
//! [`write_size`](dageist_polars_fuzz::write_size) counts the bytes of its file and the memory of
//! its level before Polars is asked of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use dageist_catalog::choices::EXTERNAL_COMPRESSION;
use dageist_engine_contract::{Call, Value};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::files::Folder;
use dageist_polars_fuzz::{ask, panics, parity};
use polars::datatypes::extension::get_extension_type_or_generic;
use polars::io::ExternalCompression;
use polars::io::ndjson::NDJsonWriterOptions;
use polars::lazy::dsl::{FileWriteFormat, SinkDestination, SinkTarget, UnifiedSinkArgs};
use polars::prelude::{
    ChunkCompareEq, Column, DataFrame, DataType, Field, IntoLazy, IntoSeries, LazyFileListReader,
    LazyFrame, LazyJsonLineReader, ListChunked, NamedFrom, PlRefPath, Schema, Series,
    StructChunked, TimeUnit, TimeZone,
};

use super::writers::{
    EXTENSION_OF_AN_EMPTY_STRUCT, Format, Kind, MAP_OF_AN_EMPTY_STRUCT, Read, Wrap, Wrote,
    changed_writers, columns, judge_cell, rows, table_of, wraps, writer_of,
};
use super::writers_csv::{ENDINGS, LEVELS};

/// The writer entry of a file of JSON lines.
const ENTRY: &str = "LazyFrame.sink_ndjson";

/// The path of a file of the folder of a side with no ending, which every `compression` takes.
const NO_ENDING: &str = "{side}/out";

/// The write of `table` to `path` as Python's `sink_ndjson` plans it with the arguments of
/// `writer`, which the harness writes apart from the builder of the adapter.
fn python_write(writer: &Call, table: &DataFrame, path: &Path) -> Result<LazyFrame, String> {
    // A Boolean of the writer, of which Python refuses `None`.
    let flag = |name: &str, default: bool| match writer.argument(name) {
        None => Ok(default),
        Some(Value::Boolean(Some(flag))) => Ok(*flag),
        _ => Err(format!("{name} is no bool")),
    };
    let level = match writer.argument("compression_level") {
        None => None,
        Some(Value::Integer(level)) => {
            Some(u32::try_from(*level).map_err(|_| "compression_level is no u32".to_owned())?)
        }
        _ => return Err("compression_level is no integer".to_owned()),
    };
    let word = match writer.argument("compression") {
        None => "uncompressed",
        Some(Value::Choice(word)) => word.as_str(),
        _ => return Err("compression is no str".to_owned()),
    };
    let failed = |error: polars::error::PolarsError| ask::first_line(&error.to_string());
    let options = NDJsonWriterOptions {
        compression: ExternalCompression::try_from(word, level).map_err(failed)?,
        check_extension: flag("check_extension", true)?,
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
            FileWriteFormat::NDJson(options),
            sink_args,
        )
        .map_err(failed)
}

/// The dtype that Polars' reader of JSON lines reads a value of `dtype` as: `String` for a dtype
/// of which it reads no value, at any depth.
fn readable(dtype: &DataType) -> DataType {
    match dtype {
        DataType::Decimal(..) | DataType::Duration(_) | DataType::Time | DataType::Binary => {
            DataType::String
        }
        DataType::List(inner) => DataType::List(Box::new(readable(inner))),
        DataType::Array(inner, width) => DataType::Array(Box::new(readable(inner)), *width),
        DataType::Struct(fields) => DataType::Struct(
            fields
                .iter()
                .map(|field| Field::new(field.name().clone(), readable(field.dtype())))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The table that the file at `path` reads as, with the dtypes of `schema`.
fn scanned(path: &Path, schema: &Arc<Schema>) -> Result<DataFrame, String> {
    let failed = |error: polars::error::PolarsError| ask::first_line(&error.to_string());
    LazyJsonLineReader::new(PlRefPath::try_from_path(path).map_err(failed)?)
        .with_schema(Some(schema.clone()))
        .finish()
        .and_then(LazyFrame::collect)
        .map_err(failed)
}

/// Whether `read` holds the column `held` of the table: the same values, or the same nulls where
/// the reader reads no value of its dtype.
fn is_the_column(read: &Column, held: &Column) -> bool {
    if readable(held.dtype()) == *held.dtype() {
        return read.dtype() == held.dtype() && read.equals_missing(held);
    }
    read.len() == held.len() && read.is_null().equal_missing(&held.is_null()).all()
}

/// What reading the file of JSON lines of `bytes`, written by the call, gives against `table`.
fn read_back(bytes: &[u8], _: &Call, table: &DataFrame) -> Read {
    static NUMBERS: AtomicUsize = AtomicUsize::new(0);
    let path: PathBuf = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "ndjson-read-back-{}-{}",
        std::process::id(),
        NUMBERS.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, bytes).expect("the file that is read back");
    let schema: Arc<Schema> = Arc::new(
        table
            .columns()
            .iter()
            .map(|column| Field::new(column.name().clone(), readable(column.dtype())))
            .collect(),
    );
    let read = panics::watch(|| scanned(&path, &schema))
        .unwrap_or_else(|panic| Err(format!("the read panics: {}", panic.message())));
    let _ = fs::remove_file(&path);
    match read {
        Ok(read)
            if read.height() == table.height()
                && read.width() == table.width()
                && read
                    .columns()
                    .iter()
                    .zip(table.columns())
                    .all(|(read, held)| is_the_column(read, held)) =>
        {
            Read::Table
        }
        Ok(read) => Read::Another(format!("{:?} of {} rows", read.schema(), read.height())),
        Err(words) => Read::Unread(words),
    }
}

/// The format of JSON lines.
const NDJSON: Format = Format {
    python_write,
    read_back,
};

/// The label of the column of a `Map` of a `Binary`.
const MAP_OF_BINARY: &str = "map of a Binary";

/// The label of the column of an extension dtype of a `Binary`.
const EXTENSION_OF_BINARY: &str = "extension of a Binary";

/// A `Map` of strings to `Binary`, of one entry, a null and one entry.
fn map_of_binary() -> Series {
    let keys = Series::new("key".into(), ["a"]);
    let values = Series::new("value".into(), [b"x".as_slice()]);
    let entry = StructChunked::from_series("".into(), 1, [keys, values].iter())
        .expect("a key and a value")
        .into_series();
    ListChunked::from_iter([Some(entry.clone()), None, Some(entry)])
        .into_series()
        .with_name("map".into())
        .cast(&DataType::Map(
            Box::new(DataType::String),
            Box::new(DataType::Binary),
        ))
        .expect("a list of entries as a map")
}

/// The columns of the dtypes: those of every writer, with a `Map` and an extension dtype of a
/// `Binary`.
fn ndjson_columns() -> Choices<Series> {
    let extension = get_extension_type_or_generic("dageist.example", &DataType::Binary, None);
    let binaries = Series::new(
        "extension".into(),
        [Some(b"a".as_slice()), None, Some(b"c")],
    );
    columns()
        .and(Choices::of(
            "column",
            [
                (MAP_OF_BINARY, map_of_binary()),
                (EXTENSION_OF_BINARY, binaries.into_extension(extension)),
            ],
        ))
        .leave_out(
            "the values of a `Decimal`, a `Duration` and a `Time` that are read back",
            "Polars' reader of JSON lines reads no value of these dtypes, at any depth: they are \
             compared as text, against the file that Polars writes, and the read by its nulls \
             alone",
        )
}

#[derive(Default)]
struct Dtypes {
    column: Option<Series>,
    wrap: Option<Wrap>,
    rows: Option<usize>,
    writer: Option<Call>,
}

/// The columns that hold a `Binary`, the dtype of one of them in a `Map` and in an extension dtype.
const HOLD_BINARY: [&str; 5] = [
    "c_Binary binary",
    "c_List_Binary_ list[binary]",
    "c_Array_Binary__2_ array[binary, 2]",
    MAP_OF_BINARY,
    EXTENSION_OF_BINARY,
];

/// The lines of the dtypes.
fn known_of_the_dtypes() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("column", HOLD_BINARY)
                .is("rows", "three rows"),
            "Polars' writer of JSON has no case for `Binary`, and panics on a column that holds \
             one, at any depth, inside a `Map` or an extension dtype too; the rule refuses it \
             before (#292)",
        )
        .saying("dageist refuses: the writer: A table written by `sink_ndjson`"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .one_of("column", HOLD_BINARY)
                .is("rows", "no row"),
            "Polars writes an empty file of a table of zero rows, also where a column holds a \
             `Binary`; the rule refuses the column there too, so that the writer takes the same \
             columns whatever the rows",
        )
        .saying("must not hold `Binary`"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().one_of(
                "column",
                [
                    "map map[str, i64]",
                    "extension ext[dageist.example]",
                    MAP_OF_AN_EMPTY_STRUCT,
                    EXTENSION_OF_AN_EMPTY_STRUCT,
                ],
            ),
            "these are free of `Binary`, but the contract gives a `Map` and an extension dtype \
             without an inner dtype, so dageist refuses each; Polars writes it",
        )
        .saying("must not hold `Binary`"),
    ]
}

#[test]
fn every_dtype_that_sink_ndjson_writes_is_what_polars_writes() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "writer-sink-ndjson-dtypes",
    )
    .expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Dtypes>::new("writer-sink-ndjson-dtypes")
        .axis(ndjson_columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(wraps(), |point, wrap| point.wrap = Some(*wrap))
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(changed_writers(ENTRY, NO_ENDING), |point, writer| {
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
                    judge_cell(NDJSON, &folder, number, call, &table)
                }
                Err(words) => Wrote::Unbuildable(words),
            };
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_dtypes(), 400);
}

/// The values of `series` cast to `dtype`.
fn cast(series: Series, dtype: &DataType) -> Series {
    series.cast(dtype).expect("values of the dtype")
}

/// The table of the options: a column of each of a few dtypes, among them a nested one, each with
/// a null.
static OPTIONS_TABLE: LazyLock<DataFrame> = LazyLock::new(|| {
    let lists = Series::new(
        "l".into(),
        [
            Some(Series::new("".into(), [1_i64, 2])),
            Some(Series::new_empty("".into(), &DataType::Int64)),
            None,
        ],
    );
    let structs = StructChunked::from_series(
        "st".into(),
        3,
        [Series::new("x".into(), [Some(1_i64), None, Some(3)])].iter(),
    )
    .expect("a struct")
    .into_series();
    let columns: Vec<Column> = vec![
        Series::new("n".into(), [Some(3_i64), None, Some(-1)]).into(),
        Series::new("s".into(), [Some("c\"\n"), Some("a b"), None]).into(),
        Series::new("f".into(), [Some(1.5), None, Some(1e20)]).into(),
        Series::new("b".into(), [Some(true), None, Some(false)]).into(),
        cast(
            Series::new("d".into(), [Some(18_263_i32), None, Some(-1)]),
            &DataType::Date,
        )
        .into(),
        cast(
            Series::new("m".into(), [Some(1_577_934_245_000_000_i64), None, Some(0)]),
            &DataType::Datetime(TimeUnit::Microseconds, Some(TimeZone::UTC)),
        )
        .into(),
        lists.into(),
        structs.into(),
    ];
    DataFrame::new(3, columns).expect("columns of three rows")
});

/// The tables of the options.
fn options_tables() -> Choices<DataFrame> {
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
    .leave_out(
        "`NaN` and the infinities, and the ends of the range of a temporal dtype",
        "the values decide what Polars writes of them, and the grid of the values holds them",
    )
}

/// Each writer of the options, by its label.
fn option_writers() -> Vec<(String, Call)> {
    let word = |word: &str| ("compression", Value::Choice(word.to_owned()));
    let level = |level: i64| ("compression_level", Value::Integer(level));
    let flag = |flag: bool| Value::Boolean(Some(flag));
    let absolute = |arguments| writer_of(ENTRY, NO_ENDING, arguments);
    let mut writers = vec![("no option".to_owned(), absolute(Vec::new()))];
    for &codec in EXTERNAL_COMPRESSION {
        writers.push((format!("compression={codec}"), absolute(vec![word(codec)])));
        for at in LEVELS {
            writers.push((
                format!("compression={codec}, compression_level={at}"),
                absolute(vec![word(codec), level(at)]),
            ));
        }
    }
    for at in [-1, 0, 9, i64::from(u32::MAX), 1 << 32] {
        writers.push((format!("compression_level={at}"), absolute(vec![level(at)])));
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
    for (label, path) in [
        ("a relative path", "out.ndjson"),
        ("a relative path into a folder", "x/out.ndjson"),
        ("a `.` part", "./out.ndjson"),
        ("an empty part", "x//out.ndjson"),
        ("a `..` part", "x/../out.ndjson"),
        ("pattern characters", "out*?[1].ndjson"),
        ("an empty path", ""),
    ] {
        writers.push((format!("path: {label}"), writer_of(ENTRY, path, Vec::new())));
    }
    for ending in ENDINGS {
        for &codec in EXTERNAL_COMPRESSION {
            for check in [true, false] {
                let path = format!("{{side}}/{ending}");
                writers.push((
                    format!("path ending {ending}, compression={codec}, check_extension={check}"),
                    writer_of(
                        ENTRY,
                        &path,
                        vec![word(codec), ("check_extension", flag(check))],
                    ),
                ));
            }
        }
    }
    writers.push((
        "several options".to_owned(),
        absolute(vec![
            word("zstd"),
            level(9),
            ("check_extension", flag(false)),
            ("maintain_order", flag(false)),
            ("mkdir", flag(true)),
        ]),
    ));
    writers
}

fn calls(choices: Vec<(String, Call)>) -> Choices<Call> {
    Choices::of("writer", choices)
        .leave_out(
            "a path that leaves the folder, such as `~/a.ndjson` or a URL",
            "the harness writes in the folders that it made alone; the catalogue's and the \
             editor's tests hold the rules of such a path",
        )
        .leave_out(
            "a folder of the path that does not exist",
            "the builder writes into a file that the caller opens, so the folder is the \
             caller's to make; the harness makes the folders that its paths read through",
        )
        .leave_out(
            "`storage_options`, `credential_provider`, `sync_on_close`, `lazy`, `engine` and \
             `optimizations`",
            "each stays at its default, and the catalogue's tests hold that each argument of one \
             is refused",
        )
}

/// A grid of a writer on one table, judged by the harness.
#[derive(Default)]
struct Point {
    table: Option<DataFrame>,
    writer: Option<Call>,
}

/// The lines of the options.
fn known_of_the_options() -> Vec<Known<Kind>> {
    let gzip = |level: i64| format!("compression=gzip, compression_level={level}");
    let mut lines = vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "writer",
                ["check_extension=None", "maintain_order=None", "mkdir=None"],
            ),
            "Python refuses `None` for each of these, which take a `bool`; no rule judges a `None` \
             of a Boolean, so the walk allows the writer, and the builder refuses it, as for a \
             reader",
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
                    10,
                    19,
                    22,
                    23,
                    i64::from(i32::MAX),
                    1 << 31,
                    i64::from(u32::MAX) - 1,
                ]
                .map(gzip),
            ),
            "Polars gives `gzip` a level past 9 as it is, and its deflate panics on it, on a table \
             with no row too; the rule refuses it before (#292)",
        )
        .saying("dageist refuses: the writer, compression_level"),
    ];
    // The deflate of a debug build asserts each level past 9, and that of a release build reads
    // `2^32 - 1` as its default level.
    let greatest = Pattern::new().is("writer", gzip(i64::from(u32::MAX)));
    lines.push(if cfg!(debug_assertions) {
        Known::new(
            Kind::PolarsPanicked,
            greatest,
            "a debug build of Polars panics on a `gzip` level of `2^32 - 1`, which a release \
             build writes as its default level; the rule refuses it before (#292)",
        )
        .saying("dageist refuses: the writer, compression_level")
    } else {
        Known::new(
            Kind::DageistRefusesOnly,
            greatest,
            "a release build of Polars writes a `gzip` level of `2^32 - 1` as its default level, \
             and a debug build panics on it; dageist refuses the level (#292)",
        )
        .saying("`compression_level` of `sink_csv` and `sink_ndjson`")
    });
    lines
}

#[test]
fn every_option_of_sink_ndjson_is_what_polars_writes() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "writer-sink-ndjson-options",
    )
    .expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Point>::new("writer-sink-ndjson-options")
        .axis(options_tables(), |point, table| {
            point.table = Some(table.clone());
        })
        .axis(calls(option_writers()), |point, writer| {
            point.writer = Some(writer.clone());
        })
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let call = point.writer.as_ref().expect("a writer");
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(NDJSON, &folder, number, call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_options(), 100);
}

/// The first and the last second of the calendar of chrono, in seconds from the Unix epoch.
const CALENDAR: [i64; 2] = [-96_465_292 * 86_400, 95_026_237 * 86_400 - 1];

/// The last second of the year -1, the first of the year 0000, the last of the year 9999 and the
/// first of the year 10000, in seconds from the Unix epoch, each with its `Datetime`.
const YEARS: [(i64, &str); 4] = [
    (-62_167_219_201, "-0001-12-31 23:59:59"),
    (-62_167_219_200, "0000-01-01 00:00:00"),
    (253_402_300_799, "9999-12-31 23:59:59"),
    (253_402_300_800, "10000-01-01 00:00:00"),
];

/// 1960-06-01 12:00:00 in seconds from the Unix epoch, when the offset of `Africa/Monrovia` had
/// seconds.
const MONROVIA_1960: i64 = -302_443_200;

/// The time zone called `name`.
fn zone(name: &'static str) -> Option<TimeZone> {
    TimeZone::opt_try_new(Some(name)).expect("a zone of the database")
}

/// The columns of the values that decide what Polars writes, of one row each.
fn value_columns() -> Choices<Series> {
    let column = |values: Series, dtype: DataType| cast(values, &dtype).with_name("v".into());
    let days = |day: i32| column(Series::new("".into(), [day]), DataType::Date);
    let at = |value: i64, dtype: DataType| column(Series::new("".into(), [value]), dtype);
    let datetime =
        |value: i64, unit, zone: Option<TimeZone>| at(value, DataType::Datetime(unit, zone));
    let duration = |value: i64, unit| at(value, DataType::Duration(unit));
    let float = |value: f64, dtype| column(Series::new("".into(), [value]), dtype);
    let (ms, us, ns) = (
        TimeUnit::Milliseconds,
        TimeUnit::Microseconds,
        TimeUnit::Nanoseconds,
    );
    let mut columns: Vec<(String, Series)> = Vec::new();
    // chrono holds the days -96465292 to 95026236 of the Unix epoch.
    for day in [
        i32::MIN,
        -96_465_293,
        -96_465_292,
        95_026_236,
        95_026_237,
        i32::MAX,
    ] {
        columns.push((format!("Date of {day}"), days(day)));
    }
    for (label, unit) in [("ms", ms), ("us", us), ("ns", ns)] {
        for end in [i64::MIN, i64::MAX] {
            columns.push((
                format!("Datetime({label}) of {end}"),
                datetime(end, unit, None),
            ));
            columns.push((
                format!("Datetime({label}, UTC) of {end}"),
                datetime(end, unit, Some(TimeZone::UTC)),
            ));
            columns.push((format!("Duration({label}) of {end}"), duration(end, unit)));
        }
        columns.push((
            format!("Duration({label}) of {}", i64::MIN + 1),
            duration(i64::MIN + 1, unit),
        ));
    }
    for (label, value) in [
        ("NaN", f64::NAN),
        ("inf", f64::INFINITY),
        ("-inf", f64::NEG_INFINITY),
    ] {
        for dtype in [DataType::Float16, DataType::Float32, DataType::Float64] {
            columns.push((format!("{dtype} of {label}"), float(value, dtype)));
        }
    }
    for (label, unit, in_a_second) in [("ms", ms, 1_000), ("us", us, 1_000_000)] {
        for (second, written) in YEARS {
            columns.push((
                format!("Datetime({label}) of {written}"),
                datetime(second * in_a_second, unit, None),
            ));
        }
        // Each zone is at a whole hour from UTC, so that the local time leaves the calendar.
        for (second, name, end) in [
            (CALENDAR[0], "Etc/GMT+12", "first"),
            (CALENDAR[1], "Etc/GMT-14", "last"),
        ] {
            columns.push((
                format!("Datetime({label}, {name}) of the {end} second of the calendar"),
                datetime(second * in_a_second, unit, zone(name)),
            ));
        }
    }
    for (label, unit, in_a_second) in [
        ("ms", ms, 1_000),
        ("us", us, 1_000_000),
        ("ns", ns, 1_000_000_000),
    ] {
        columns.push((
            format!("Datetime({label}, Africa/Monrovia) of 1960-06-01"),
            datetime(MONROVIA_1960 * in_a_second, unit, zone("Africa/Monrovia")),
        ));
    }
    // The shortest text of each reads back as its neighbour where it is parsed as a `Float64`
    // and then rounded to a `Float32`.
    for bits in [0x15ae_43fd_u32, 0x95ae_43fd] {
        columns.push((
            format!("Float32 of bits {bits:#010x}"),
            column(
                Series::new("".into(), [f32::from_bits(bits)]),
                DataType::Float32,
            ),
        ));
    }
    for (label, value) in [("2^127 - 1", (1_u128 << 127) - 1), ("2^127", 1 << 127)] {
        columns.push((
            format!("UInt128 of {label}"),
            column(Series::new("".into(), [value]), DataType::UInt128),
        ));
    }
    Choices::of("values", columns).leave_out(
        "another value at an end of its range, such as an integer below 2^127, a finite float, a \
         `Date` of the calendar, a `Time`, a `String` or a `Decimal`",
        "a probe of Python Polars reads each back, or Polars' reader of JSON lines reads no value \
         of the dtype, and the grid of the dtypes writes values of each dtype",
    )
}

#[derive(Default)]
struct Values {
    column: Option<Series>,
    wrap: Option<Wrap>,
    writer: Option<Call>,
}

/// The lines of the values.
fn known_of_the_values() -> Vec<Known<Kind>> {
    let days = [i32::MIN, -96_465_293, 95_026_237, i32::MAX].map(|day| format!("Date of {day}"));
    let ends = ["ms", "us"].into_iter().flat_map(|unit| {
        [i64::MIN, i64::MAX].into_iter().flat_map(move |end| {
            [
                format!("Datetime({unit}) of {end}"),
                format!("Datetime({unit}, UTC) of {end}"),
            ]
        })
    });
    let floats = ["NaN", "inf", "-inf"]
        .into_iter()
        .flat_map(|value| ["f16", "f32", "f64"].map(|dtype| format!("{dtype} of {value}")));
    let mut lines = vec![
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("values", days),
            "Polars' writer of JSON panics as it formats a day outside the calendar of chrono, \
             which Polars formats by; the values decide it, and no rule judges them (#292)",
        )
        .saying("out-of-range date"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("values", ends),
            "a `Datetime` of `ms` or `us` at an end of the range of `Int64` is outside the \
             calendar that Polars formats by, and Polars' writer of JSON panics as it formats one; \
             the values decide it, and no rule judges them (#292)",
        )
        .saying("out-of-range datetime"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().is("values", format!("Duration(ms) of {}", i64::MIN)),
            "chrono's `Duration` lacks `-2^63` milliseconds, and Polars' writer of JSON panics as \
             it makes one; the value decides it, and no rule judges it (#292)",
        )
        .saying("out-of-range in duration conversion"),
        Known::new(
            Kind::Unread,
            Pattern::new().one_of("values", floats),
            "Polars' writer of JSON writes `NaN` and the infinities as `null`, as JSON lacks a \
             number for them, and they read back as nulls; the values decide it, and no rule \
             judges them (#292)",
        )
        .saying("it reads back another table"),
        Known::new(
            Kind::Unread,
            Pattern::new().one_of(
                "values",
                ["ms", "us", "ns"]
                    .map(|unit| format!("Datetime({unit}, Africa/Monrovia) of 1960-06-01")),
            ),
            "Polars writes the offset of a time zone in whole minutes, so a `Datetime` whose \
             offset has seconds, such as one of `Africa/Monrovia` before 1972, reads back as \
             another `Datetime`; the values decide it, and no rule judges them (#292)",
        )
        .saying("it reads back another table"),
        Known::new(
            Kind::Unread,
            Pattern::new().one_of(
                "values",
                ["ms", "us"].into_iter().flat_map(|unit| {
                    [YEARS[0].1, YEARS[3].1].map(|written| format!("Datetime({unit}) of {written}"))
                }),
            ),
            "Polars writes a year before 0000 or past 9999 with a sign, and its reader of JSON \
             lines refuses that string as a naive `Datetime`; the values decide it, and no rule \
             judges them (#292)",
        )
        .saying("cannot parse"),
        Known::new(
            Kind::Unread,
            Pattern::new().one_of(
                "values",
                ["ms", "us"].into_iter().flat_map(|unit| {
                    [("Etc/GMT+12", "first"), ("Etc/GMT-14", "last")].map(|(name, end)| {
                        format!("Datetime({unit}, {name}) of the {end} second of the calendar")
                    })
                }),
            ),
            "the local time of each is outside the calendar of chrono, which Polars formats and \
             reads by: Polars writes it, and its reader of JSON lines refuses it; the values \
             decide it, and no rule judges them (#292)",
        )
        .saying("cannot parse"),
        Known::new(
            Kind::Unread,
            Pattern::new().is("values", "UInt128 of 2^127"),
            "Polars' reader of JSON lines reads each integer through an `Int128`, so it refuses a \
             `UInt128` of 2^127 or more; the value decides it, and no rule judges it (#292)",
        )
        .saying("(u128) as u128"),
        Known::new(
            Kind::Unread,
            Pattern::new().one_of(
                "values",
                ["Float32 of bits 0x15ae43fd", "Float32 of bits 0x95ae43fd"],
            ),
            "Polars' reader of JSON lines parses a `Float32` as a `Float64` and rounds it again, so \
             that each of these two reads back as its neighbour; the values decide it, and no rule \
             judges them (#292)",
        )
        .saying("it reads back another table"),
    ];
    // The reader of a debug build asserts the multiplication that makes a `Datetime` of `ns`, and
    // that of a release build reads the value back.
    if cfg!(debug_assertions) {
        lines.push(
            Known::new(
                Kind::Unread,
                Pattern::new().one_of(
                    "values",
                    [
                        format!("Datetime(ns) of {}", i64::MIN),
                        format!("Datetime(ns, UTC) of {}", i64::MIN),
                    ],
                ),
                "a debug build of Polars panics as it reads the smallest `Datetime` of `ns` back, \
                 on an overflow check of its conversion (`polars-core`, \
                 `chunked_array/temporal/conversion.rs`); a release build reads it back (#292)",
            )
            .saying("the read panics: attempt to multiply with overflow"),
        );
    }
    lines
}

#[test]
fn a_value_at_the_edge_of_json_is_what_polars_writes_or_panics_on() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "writer-sink-ndjson-values",
    )
    .expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let writers = [
        ("no option", writer_of(ENTRY, NO_ENDING, Vec::new())),
        (
            "compression=gzip",
            writer_of(
                ENTRY,
                NO_ENDING,
                vec![("compression", Value::Choice("gzip".to_owned()))],
            ),
        ),
    ];
    let verdicts = Grid::<Values>::new("writer-sink-ndjson-values")
        .axis(value_columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(wraps(), |point, wrap| point.wrap = Some(*wrap))
        .axis(Choices::of("writer", writers), |point, writer| {
            point.writer = Some(writer.clone());
        })
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let wrap = point.wrap.expect("a wrap");
            let call = point.writer.as_ref().expect("a writer");
            let outcome = match table_of(column, wrap, 1) {
                Ok(table) => {
                    let number = numbers.fetch_add(1, Ordering::Relaxed);
                    judge_cell(NDJSON, &folder, number, call, &table)
                }
                Err(words) => Wrote::Unbuildable(words),
            };
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_values(), 100);
}
