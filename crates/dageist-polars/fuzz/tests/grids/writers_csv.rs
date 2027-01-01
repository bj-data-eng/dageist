//! The grids of this file hold `LazyFrame.sink_csv` to Polars, on the harness of
//! [`writers`](super::writers). The harness writes the same table to a path of its own, as
//! Python's `sink_csv` writes to a path, and reads each argument as Python's wrapper and binding
//! read it, apart from the builder. The two agree where both refuse, or both write the same bytes
//! and the file reads back as the table. A file sink runs in one of Polars' engines, the
//! streaming engine, so no grid has an axis of engines.
//!
//! A CSV file holds no dtype. The harness reads a written file by the separator, the quote
//! character, the last byte of the `line_terminator`, the header, the `null_value` and the
//! `decimal_comma` of the writer, with the dtype of each column of the table. It reads a column of
//! a temporal dtype whose format the writer gives as `String`, and compares it with the text of
//! that format, and reads a column of a dtype that the reader reads no value of, such as `Null`,
//! as `String` and compares it with nulls.
//!
//! - `writer-sink-csv-dtypes`: each column of every dtype of Python but `Object`, alone, in a
//!   `List`, in an `Array` and as the field of a `Struct`, on three rows and none, with no option
//!   and with each option but `path` changed.
//! - `writer-sink-csv-options`: a table of several dtypes, with rows and none, and a table of no
//!   column, with each level of each codec at its edges, `float_precision` at its edges, each value
//!   of each Boolean, each word of a choice, each ending of the path against each `compression` and
//!   each form of a relative or absolute path inside the folder of the cell.
//! - `writer-sink-csv-characters`: `separator` against `quote_char` and `quote_style`.
//! - `writer-sink-csv-line-ends`: `line_terminator` against `separator`, `quote_char` and
//!   `quote_style`.
//! - `writer-sink-csv-nulls`: `null_value` against `separator`, `quote_char`, `line_terminator` and
//!   `quote_style`.
//! - `writer-sink-csv-formats`: each format of each temporal parameter against `separator`,
//!   `quote_char` and `quote_style`.
//! - `writer-sink-csv-floats`: `float_scientific`, `decimal_comma` and `float_precision` against
//!   `separator` and `quote_style`.
//! - `writer-sink-csv-zoned-formats`: each specifier of a time zone that chrono writes, on a
//!   `Datetime` with a time zone, against `separator`, `quote_char` and `quote_style`.
//! - `writer-sink-csv-decimal-comma`: `decimal_comma` against a `quote_char` of `,`, a
//!   `line_terminator` that holds `,`, `separator` and `quote_style`.
//! - `writer-sink-csv-values`: a `Date` and a `Datetime` past the calendar that Polars formats by,
//!   a `Datetime` whose offset has seconds and a `Datetime` with a time zone whose local time is
//!   outside that calendar, which the values alone decide, with no option, with a `date_format` and
//!   a `datetime_format`, with a `quote_style` of `"always"` and with `gzip`.
//!
//! What the axes leave out, and why, each on its axis and named in the tally. What a CSV file
//! cannot hold, such as the dtype of a column or a null beside an empty string, the lines that
//! name a cell not read back say. Each cell writes in
//! a folder of its own that the harness made, inside `CARGO_TARGET_TMPDIR`, and the guard of
//! [`write_size`](dageist_polars_fuzz::write_size) counts the bytes of its file and the memory of
//! its level before Polars is asked of it.

use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use dageist_catalog::choices::{CSV_QUOTE_STYLE, EXTERNAL_COMPRESSION};
use dageist_catalog::{DefaultValue, Kind as ParameterKind, ValueType};
use dageist_engine_contract::{Call, Value};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::files::{self, Folder};
use dageist_polars_fuzz::{ask, panics, parity, write_size};
use polars::io::ExternalCompression;
use polars::io::SerReader;
use polars::io::csv::write::{CsvWriterOptions, QuoteStyle, SerializeOptions};
use polars::lazy::dsl::{FileWriteFormat, SinkDestination, SinkTarget, UnifiedSinkArgs};
use polars::prelude::{
    Column, CsvReadOptions, DataFrame, DataType, IntoLazy, IntoSeries, LazyFrame, NamedFrom,
    NullValues, PlRefPath, Schema, Series, StringChunked, TimeUnit, TimeZone, col,
};

use super::writers::{
    EXTENSION_OF_AN_EMPTY_STRUCT, Format, Kind, MAP_OF_AN_EMPTY_STRUCT, Read, Wrap, Wrote, columns,
    judge_cell, rows, table_of, wraps, writer_of,
};

/// The path of a file of the folder of a side with no ending, which every `compression` takes.
const NO_ENDING: &str = "{side}/out";

/// The CSV writer of `path` with `arguments` beside it.
fn writer(path: &str, arguments: Vec<(&'static str, Value)>) -> Call {
    writer_of("LazyFrame.sink_csv", path, arguments)
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn choice(word: &str) -> Value {
    Value::Choice(word.to_owned())
}

fn flag(value: bool) -> Value {
    Value::Boolean(Some(value))
}

/// The write of `table` to `path` as Python's `sink_csv` plans it with the arguments of `writer`,
/// which the harness writes apart from the builder of the adapter.
fn python_write(writer: &Call, table: &DataFrame, path: &Path) -> Result<LazyFrame, String> {
    // A string of the writer, or `default` where the writer does not give it.
    let text = |name: &str, default: &str| match writer.argument(name) {
        None => Ok(default.to_owned()),
        Some(Value::String(written)) => Ok(written.clone()),
        _ => Err(format!("{name} is no str")),
    };
    // A Boolean of the writer, of which Python refuses `None`.
    let boolean = |name: &str, default: bool| match writer.argument(name) {
        None => Ok(default),
        Some(Value::Boolean(Some(set))) => Ok(*set),
        _ => Err(format!("{name} is no bool")),
    };
    let unsigned = |name: &str| match writer.argument(name) {
        None => Ok(None),
        Some(Value::Integer(value)) => u64::try_from(*value)
            .map(Some)
            .map_err(|_| format!("{name} is negative")),
        _ => Err(format!("{name} is no integer")),
    };
    // The wrapper takes a string of one byte, and gives its `ord` to the binding.
    let byte = |name: &str, default: &str| match text(name, default)?.as_bytes() {
        [byte] => Ok(*byte),
        _ => Err(format!("{name} is not a single byte")),
    };
    let separator = byte("separator", ",")?;
    let quote_char = byte("quote_char", "\"")?;
    // The wrapper reads an empty `null_value` as `None`, whose default is the empty string.
    let null = text("null_value", "")?;
    let quote_style = match writer.argument("quote_style") {
        None => QuoteStyle::Necessary,
        Some(Value::Choice(word)) => match word.as_str() {
            "necessary" => QuoteStyle::Necessary,
            "always" => QuoteStyle::Always,
            "non_numeric" => QuoteStyle::NonNumeric,
            "never" => QuoteStyle::Never,
            other => return Err(format!("no quote_style {other}")),
        },
        _ => return Err("quote_style is no str".to_owned()),
    };
    let format = |name: &str| match writer.argument(name) {
        None => Ok(None),
        Some(Value::String(written)) => Ok(Some(written.as_str().into())),
        _ => Err(format!("{name} is no str")),
    };
    let float_scientific = match writer.argument("float_scientific") {
        None => None,
        Some(Value::Boolean(set)) => *set,
        _ => return Err("float_scientific is no bool".to_owned()),
    };
    let serialize_options = SerializeOptions {
        date_format: format("date_format")?,
        time_format: format("time_format")?,
        datetime_format: format("datetime_format")?,
        float_scientific,
        float_precision: unsigned("float_precision")?
            .map(|precision| usize::try_from(precision).map_err(|error| error.to_string()))
            .transpose()?,
        decimal_comma: boolean("decimal_comma", false)?,
        separator,
        quote_char,
        null: null.into(),
        line_terminator: text("line_terminator", "\n")?.into(),
        quote_style,
    };
    let level = unsigned("compression_level")?
        .map(|level| u32::try_from(level).map_err(|_| "compression_level is no u32".to_owned()))
        .transpose()?;
    let word = match writer.argument("compression") {
        None => "uncompressed",
        Some(Value::Choice(word)) => word.as_str(),
        _ => return Err("compression is no str".to_owned()),
    };
    let failed = |error: polars::error::PolarsError| ask::first_line(&error.to_string());
    let options = CsvWriterOptions {
        include_bom: boolean("include_bom", false)?,
        compression: ExternalCompression::try_from(word, level).map_err(failed)?,
        check_extension: boolean("check_extension", true)?,
        include_header: boolean("include_header", true)?,
        serialize_options: Arc::new(serialize_options),
        ..CsvWriterOptions::default()
    };
    let sink_args = UnifiedSinkArgs {
        mkdir: boolean("mkdir", false)?,
        maintain_order: boolean("maintain_order", true)?,
        ..UnifiedSinkArgs::default()
    };
    let target = SinkTarget::Path(PlRefPath::try_from_path(path).map_err(failed)?);
    table
        .clone()
        .lazy()
        .sink(
            SinkDestination::File { target },
            FileWriteFormat::Csv(options),
            sink_args,
        )
        .map_err(failed)
}

/// Whether Polars' CSV reader reads a value of `dtype`.
fn is_read(dtype: &DataType) -> bool {
    !matches!(
        dtype,
        DataType::Null
            | DataType::Binary
            | DataType::Duration(_)
            | DataType::List(_)
            | DataType::Array(..)
            | DataType::Struct(_)
            | DataType::Map(..)
            | DataType::Extension(..)
    )
}

/// The column of `table` as the file that `writer` writes is read: the column itself where the
/// reader reads its dtype, the text of its format where the writer gives one, and nulls of
/// `String` where the reader reads no value of the dtype.
fn expected(writer: &Call, table: &DataFrame, column: &Column) -> Result<Column, String> {
    let name = column.name().clone();
    let format = match column.dtype() {
        DataType::Date => writer.argument("date_format"),
        DataType::Time => writer.argument("time_format"),
        DataType::Datetime(..) => writer.argument("datetime_format"),
        _ => None,
    };
    if let Some(Value::String(format)) = format {
        // A column of no value has no text, also under a format that Polars formats no value by.
        if column.is_empty() {
            return Ok(Series::new_empty(name, &DataType::String).into());
        }
        let text = table
            .clone()
            .lazy()
            .select([col(name.clone()).dt().to_string(format)])
            .collect()
            .map_err(|error| ask::first_line(&error.to_string()))?;
        return Ok(text.columns()[0].clone());
    }
    if is_read(column.dtype()) {
        return Ok(column.clone());
    }
    Ok(Series::full_null(name, column.len(), &DataType::String).into())
}

/// The table that the file of `bytes`, written by `writer`, reads as, and the table that it is
/// held to.
fn read(bytes: &[u8], writer: &Call, table: &DataFrame) -> Result<(DataFrame, DataFrame), String> {
    let first_byte = |name: &str, default: u8| match writer.argument(name) {
        Some(Value::String(written)) => written.bytes().next().unwrap_or(default),
        _ => default,
    };
    let separator = first_byte("separator", b',');
    let quote_char = first_byte("quote_char", b'"');
    let eol_char = match writer.argument("line_terminator") {
        Some(Value::String(written)) => written.bytes().last().unwrap_or(b'\n'),
        _ => b'\n',
    };
    let set = |name: &str, default: bool| match writer.argument(name) {
        Some(Value::Boolean(Some(set))) => *set,
        _ => default,
    };
    let has_header = set("include_header", true);
    let decimal_comma = set("decimal_comma", false);
    let null = match writer.argument("null_value") {
        Some(Value::String(written)) if !written.is_empty() => Some(written.clone()),
        _ => None,
    };
    let columns: Vec<Column> = table
        .columns()
        .iter()
        .map(|column| expected(writer, table, column))
        .collect::<Result<_, _>>()?;
    let mut schema = Schema::default();
    for column in &columns {
        schema.with_column(column.name().clone(), column.dtype().clone());
    }
    let schema = Arc::new(schema);
    let held = DataFrame::new(table.height(), columns).map_err(|error| error.to_string())?;
    let options = CsvReadOptions::default()
        .with_has_header(has_header)
        .with_infer_schema_length(Some(0))
        .map_parse_options(|parse| {
            parse
                .with_separator(separator)
                .with_quote_char(Some(quote_char))
                .with_eol_char(eol_char)
                .with_null_values(
                    null.clone()
                        .map(|null| NullValues::AllColumnsSingle(null.into())),
                )
                .with_decimal_comma(decimal_comma)
        });
    let options = if has_header {
        options.with_schema_overwrite(Some(schema))
    } else {
        options.with_schema(Some(schema))
    };
    let bytes = bytes.to_vec();
    let read = panics::watch(|| {
        options
            .clone()
            .into_reader_with_file_handle(Cursor::new(bytes.clone()))
            .finish()
            .map_err(|error| ask::first_line(&error.to_string()))
    })
    .unwrap_or_else(|panic| Err(format!("the read panics: {}", panic.message())))?;
    Ok((read, held))
}

/// What reading the CSV file of `bytes` gives against `table`.
fn read_back(bytes: &[u8], writer: &Call, table: &DataFrame) -> Read {
    match read(bytes, writer, table) {
        Ok((read, held)) if read.schema() == held.schema() && read.equals_missing(&held) => {
            Read::Table
        }
        Ok((read, _)) => Read::Another(format!("{:?} of {} rows", read.schema(), read.height())),
        Err(words) => Read::Unread(words),
    }
}

/// The CSV format.
const CSV: Format = Format {
    python_write,
    read_back,
};

/// A grid of a writer on one table, judged by the harness.
#[derive(Default)]
struct Point {
    table: Option<DataFrame>,
    writer: Option<Call>,
}

/// Judges each writer of `writers` on each table of `tables`, and holds the cells to `known`,
/// of which at least `judged_at_least` are judged.
fn hold_writers(
    name: &'static str,
    judged_at_least: usize,
    tables: Choices<DataFrame>,
    writers: Choices<Call>,
    known: &[Known<Kind>],
) {
    let folder =
        Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), name).expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Point>::new(name)
        .axis(tables, |point, table| point.table = Some(table.clone()))
        .axis(writers, |point, writer| point.writer = Some(writer.clone()))
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let call = point.writer.as_ref().expect("a writer");
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(CSV, &folder, number, call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(known, judged_at_least);
}

/// The columns of the dtypes of the grids of options, with a null in each and a `NaN`.
fn typed_table() -> DataFrame {
    let cast = |series: Series, dtype: DataType| series.cast(&dtype).expect("values of the dtype");
    let columns: Vec<Column> = vec![
        Series::new("n".into(), [Some(3_i64), None, Some(-1)]).into(),
        Series::new("s".into(), [Some("c"), Some("a b"), None]).into(),
        Series::new("f".into(), [Some(f64::NAN), None, Some(1e20)]).into(),
        Series::new("b".into(), [Some(true), None, Some(false)]).into(),
        cast(
            Series::new("d".into(), [Some(18_263_i32), None, Some(-1)]),
            DataType::Date,
        )
        .into(),
        cast(
            Series::new("m".into(), [Some(1_577_934_245_000_000_i64), None, Some(0)]),
            DataType::Datetime(TimeUnit::Microseconds, None),
        )
        .into(),
        cast(
            Series::new("t".into(), [Some(11_045_000_000_000_i64), None, Some(0)]),
            DataType::Time,
        )
        .into(),
    ];
    DataFrame::new(3, columns).expect("columns of three rows")
}

/// The tables of the options.
fn tables() -> Choices<DataFrame> {
    let table = typed_table();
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

/// The edges of a level: each side of each range of `gzip` and of `zstd`, and of a `UInt32`.
pub(super) const LEVELS: [i64; 13] = [
    -1,
    0,
    1,
    9,
    10,
    19,
    22,
    23,
    i32::MAX as i64,
    1 << 31,
    u32::MAX as i64 - 1,
    u32::MAX as i64,
    1 << 32,
];

/// `float_precision` at each side of 0 and of 65535, and past a `UInt32`.
const PRECISIONS: [i64; 8] = [-1, 0, 1, 65_535, 65_536, 1 << 32, i64::MAX, 2];

/// The endings of a path that the check of the ending tells apart.
pub(super) const ENDINGS: [&str; 9] = [
    "out",
    "out.csv",
    "out.gz",
    "out.zst",
    "out.zstd",
    "out.GZ",
    ".gz",
    "out.",
    "out.csv.gz",
];

/// The writers of the options, by their labels.
fn option_writers() -> Vec<(String, Call)> {
    let absolute = |arguments| writer(NO_ENDING, arguments);
    let mut writers = vec![("no option".to_owned(), absolute(Vec::new()))];
    let entry = dageist_catalog::entry("LazyFrame.sink_csv").expect("the writer entry");
    for &codec in EXTERNAL_COMPRESSION {
        writers.push((
            format!("compression={codec}"),
            absolute(vec![("compression", choice(codec))]),
        ));
        for level in LEVELS {
            writers.push((
                format!("compression={codec}, compression_level={level}"),
                absolute(vec![
                    ("compression", choice(codec)),
                    ("compression_level", Value::Integer(level)),
                ]),
            ));
        }
    }
    for level in [-1, 0, 9, i64::from(u32::MAX), 1 << 32] {
        writers.push((
            format!("compression_level={level}"),
            absolute(vec![("compression_level", Value::Integer(level))]),
        ));
    }
    for precision in PRECISIONS {
        writers.push((
            format!("float_precision={precision}"),
            absolute(vec![("float_precision", Value::Integer(precision))]),
        ));
    }
    for parameter in entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.kind() == ParameterKind::Boolean)
    {
        let name = parameter.name();
        for (label, value) in [("True", Some(true)), ("False", Some(false)), ("None", None)] {
            writers.push((
                format!("{name}={label}"),
                absolute(vec![(name, Value::Boolean(value))]),
            ));
        }
    }
    for &style in CSV_QUOTE_STYLE {
        writers.push((
            format!("quote_style={style}"),
            absolute(vec![("quote_style", choice(style))]),
        ));
    }
    for (label, path) in [
        ("a relative path", "out.csv"),
        ("a relative path into a folder", "x/out.csv"),
        ("a `.` part", "./out.csv"),
        ("an empty part", "x//out.csv"),
        ("a `..` part", "x/../out.csv"),
        ("pattern characters", "out*?[1].csv"),
        ("an empty path", ""),
    ] {
        writers.push((format!("path: {label}"), writer(path, Vec::new())));
    }
    for ending in ENDINGS {
        for &codec in EXTERNAL_COMPRESSION {
            for check in [true, false] {
                let path = format!("{{side}}/{ending}");
                writers.push((
                    format!("path ending {ending}, compression={codec}, check_extension={check}"),
                    writer(
                        &path,
                        vec![
                            ("compression", choice(codec)),
                            ("check_extension", flag(check)),
                        ],
                    ),
                ));
            }
        }
    }
    writers.push((
        "several options".to_owned(),
        absolute(vec![
            ("include_bom", flag(true)),
            ("include_header", flag(false)),
            ("compression", choice("zstd")),
            ("compression_level", Value::Integer(9)),
            ("separator", string(";")),
            ("quote_char", string("'")),
            ("line_terminator", string("\r\n")),
            ("null_value", string("NA")),
            ("float_precision", Value::Integer(2)),
            ("maintain_order", flag(false)),
        ]),
    ));
    writers
}

fn calls(choices: Vec<(String, Call)>) -> Choices<Call> {
    Choices::of("writer", choices)
}

/// The writers of the options, with what the axis leaves out.
fn options() -> Choices<Call> {
    calls(option_writers())
        .leave_out(
            "a path that leaves the folder, such as `~/a.csv` or a URL",
            "the harness writes in the folders that it made alone; the catalogue's and the \
             editor's tests hold the rules of such a path",
        )
        .leave_out(
            "a folder of the path that does not exist",
            "the builder writes into a file that the caller opens, so the folder is the \
             caller's to make; the harness makes the folders that its paths read through",
        )
        .leave_out(
            "`batch_size`, `storage_options`, `credential_provider`, `sync_on_close`, `lazy`, \
             `engine` and `optimizations`",
            "each stays at its default, and the catalogue's tests hold that each argument of one \
             is refused",
        )
}

/// The writers of the dtypes: that of no option, and those that change one option that the entry
/// offers. An option of a kind or a name with no changed value stops the grid.
fn changed_writers() -> Choices<Call> {
    let entry = dageist_catalog::entry("LazyFrame.sink_csv").expect("the writer entry");
    let mut writers = vec![("no option".to_owned(), writer(NO_ENDING, Vec::new()))];
    for parameter in entry.parameters() {
        let name = parameter.name();
        let changed: Vec<(String, Value)> = match (parameter.kind(), parameter.default().value()) {
            // The writer of each cell names its path. A path of another name stops the grid.
            (ParameterKind::Path, _) if name == "path" => Vec::new(),
            (ParameterKind::Held(_), _) => Vec::new(),
            (ParameterKind::Choice(words), _) => words
                .iter()
                .map(|&word| (word.to_owned(), choice(word)))
                .collect(),
            (ParameterKind::Boolean, DefaultValue::Boolean(default)) => vec![(
                if default { "False" } else { "True" }.to_owned(),
                flag(!default),
            )],
            (ParameterKind::Boolean, DefaultValue::Unset) => vec![
                ("True".to_owned(), flag(true)),
                ("False".to_owned(), flag(false)),
            ],
            (ParameterKind::Value(ValueType::Integer), _) => {
                vec![("1".to_owned(), Value::Integer(1))]
            }
            (ParameterKind::Value(ValueType::String), _) => {
                let value = match name {
                    "separator" => ";",
                    "line_terminator" => "\r\n",
                    "quote_char" => "'",
                    "datetime_format" => "%Y%m%dT%H%M%S",
                    "date_format" => "%Y%m%d",
                    "time_format" => "%H%M%S",
                    "null_value" => "NA",
                    other => panic!("no changed value of `{other}`"),
                };
                vec![(format!("{value:?}"), string(value))]
            }
            (kind, default) => panic!("no changed value of `{name}`: {kind:?}, {default:?}"),
        };
        for (label, value) in changed {
            writers.push((
                format!("{name}={label}"),
                writer(NO_ENDING, vec![(name, value)]),
            ));
        }
    }
    Choices::of("writer", writers).leave_out(
        "two options changed at once",
        "the grid of the options crosses several options together, not each pair",
    )
}

#[derive(Default)]
struct Dtypes {
    column: Option<Series>,
    wrap: Option<Wrap>,
    rows: Option<usize>,
    writer: Option<Call>,
}

#[test]
fn every_dtype_that_sink_csv_writes_is_what_polars_writes() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "writer-sink-csv-dtypes",
    )
    .expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Dtypes>::new("writer-sink-csv-dtypes")
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(wraps(), |point, wrap| point.wrap = Some(*wrap))
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(changed_writers(), |point, writer| {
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
                    judge_cell(CSV, &folder, number, call, &table)
                }
                Err(words) => Wrote::Unbuildable(words),
            };
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_dtypes(), 400);
}

#[test]
fn every_option_of_sink_csv_is_what_polars_writes() {
    hold_writers(
        "writer-sink-csv-options",
        100,
        tables(),
        options(),
        &known_of_the_options(),
    );
}

/// The table of the characters: a string that holds each punctuation character and blank that the
/// axes of separators and quote characters write, an empty string, numeric values that write `-`
/// and `.`, a date, a `Datetime` and a Boolean.
static CHARACTERS_TABLE: LazyLock<DataFrame> = LazyLock::new(|| {
    let cast = |series: Series, dtype: DataType| series.cast(&dtype).expect("values of the dtype");
    let columns: Vec<Column> = vec![
        Series::new("s".into(), ["a,b;c|d\te f:g%h'i\"j1+-.\r\nk", "", "x"]).into(),
        Series::new("n".into(), [-10_i64, 1, 0]).into(),
        Series::new("f".into(), [1.5, -0.25, 3.0]).into(),
        cast(Series::new("d".into(), [18_263_i32, 0, -1]), DataType::Date).into(),
        cast(
            Series::new("m".into(), [1_577_934_245_000_000_i64, 0, 1]),
            DataType::Datetime(TimeUnit::Microseconds, None),
        )
        .into(),
        Series::new("b".into(), [true, false, true]).into(),
    ];
    DataFrame::new(3, columns).expect("columns of three rows")
});

/// The table of the characters, with rows and with none.
fn character_tables() -> Choices<DataFrame> {
    Choices::of(
        "table",
        [
            ("three rows", CHARACTERS_TABLE.clone()),
            ("no row", CHARACTERS_TABLE.clear()),
        ],
    )
}

/// The label of a character on an axis.
fn named(character: &str) -> String {
    format!("{character:?}")
}

/// The axis of the strings `values` of `parameter`.
fn strings(parameter: &'static str, values: &[&str]) -> Choices<String> {
    Choices::of(
        parameter,
        values
            .iter()
            .map(|&value| (named(value), value.to_owned()))
            .collect::<Vec<_>>(),
    )
}

/// The leave-out of each other byte of one character: an ASCII letter or digit, which is refused
/// as `a` and `1` are, or a byte that the rules do not tell apart from `,` without
/// `decimal_comma`.
const ANOTHER_BYTE: (&str, &str) = (
    "another byte of one character, such as `~`",
    "an ASCII letter or digit is refused as `a` and `1` are, which the axis holds; without \
     `decimal_comma`, which this grid does not give, no rule tells another such byte apart from \
     `,`, and Polars writes it as it writes `,`, which the axis holds",
);

/// The separators of the grid of the characters: each that a rule tells apart, and each
/// punctuation character and blank that the string of the table holds.
const SEPARATORS: [&str; 18] = [
    ",", ";", "|", "\t", " ", ":", "%", "\"", "'", "1", "a", "+", "-", ".", "\n", "\r", "", "é",
];

/// The quote characters of the grid of the characters.
const QUOTES: [&str; 18] = [
    "\"", "'", "%", "|", ",", ";", "\t", " ", ":", "1", "a", "+", "-", ".", "\n", "\r", "", "é",
];

/// Each word of `quote_style`, and none.
fn styles() -> Vec<(String, Option<&'static str>)> {
    std::iter::once(("unset".to_owned(), None))
        .chain(
            CSV_QUOTE_STYLE
                .iter()
                .map(|&style| (style.to_owned(), Some(style))),
        )
        .collect()
}

/// A writer of `arguments` with `quote_style` where one is given.
fn styled(mut arguments: Vec<(&'static str, Value)>, style: Option<&'static str>) -> Call {
    if let Some(style) = style {
        arguments.push(("quote_style", choice(style)));
    }
    writer(NO_ENDING, arguments)
}

/// A grid of two characters and `quote_style` on the tables of the characters.
#[derive(Default)]
struct Characters {
    table: Option<DataFrame>,
    first: Option<String>,
    second: Option<String>,
    third: Option<String>,
    style: Option<Option<&'static str>>,
}

/// Judges each pair of a choice of `firsts` and of `seconds`, given to the parameters `names`,
/// with each `quote_style`, on the tables of the characters.
fn hold_pairs(
    name: &'static str,
    names: [&'static str; 2],
    firsts: Choices<String>,
    seconds: Choices<String>,
    known: &[Known<Kind>],
) {
    let folder =
        Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), name).expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Characters>::new(name)
        .axis(character_tables(), |point, table| {
            point.table = Some(table.clone());
        })
        .axis(firsts, |point, value| point.first = Some(value.clone()))
        .axis(seconds, |point, value| point.second = Some(value.clone()))
        .axis(Choices::of("quote_style", styles()), |point, style| {
            point.style = Some(*style);
        })
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let first = point.first.as_ref().expect("a value");
            let second = point.second.as_ref().expect("a value");
            let call = styled(
                vec![(names[0], string(first)), (names[1], string(second))],
                point.style.expect("a style"),
            );
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(CSV, &folder, number, &call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(known, 100);
}

#[test]
fn each_separator_beside_each_quote_char_of_sink_csv_is_what_polars_writes() {
    hold_pairs(
        "writer-sink-csv-characters",
        ["separator", "quote_char"],
        strings("separator", &SEPARATORS).leave_out(ANOTHER_BYTE.0, ANOTHER_BYTE.1),
        strings("quote_char", &QUOTES).leave_out(ANOTHER_BYTE.0, ANOTHER_BYTE.1),
        &known_of_the_characters(),
    );
}

/// The line terminators of the grid of the ends of lines: each that a rule tells apart.
const TERMINATORS: [&str; 15] = [
    "\n", "\r\n", "\r", "|\n", "\n|", ";", ";\n", ",", "\"", "x", "1", "END", "+-.", "x\n", "",
];

/// Judges each choice of three parameters, given to `names`, with each `quote_style`, on the
/// tables of the characters.
fn hold_triples(
    name: &'static str,
    names: [&'static str; 3],
    first: Choices<String>,
    second: Choices<String>,
    third: Choices<String>,
    known: &[Known<Kind>],
) {
    let folder =
        Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), name).expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let verdicts = Grid::<Characters>::new(name)
        .axis(character_tables(), |point, table| {
            point.table = Some(table.clone());
        })
        .axis(first, |point, value| point.first = Some(value.clone()))
        .axis(second, |point, value| point.second = Some(value.clone()))
        .axis(third, |point, value| point.third = Some(value.clone()))
        .axis(Choices::of("quote_style", styles()), |point, style| {
            point.style = Some(*style);
        })
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let values = [&point.first, &point.second, &point.third]
                .map(|value| value.as_ref().expect("a value"));
            let arguments = names
                .iter()
                .zip(values)
                .map(|(&name, value)| (name, string(value)))
                .collect();
            let call = styled(arguments, point.style.expect("a style"));
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(CSV, &folder, number, &call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(known, 100);
}

#[test]
fn each_line_terminator_of_sink_csv_is_what_polars_writes() {
    hold_triples(
        "writer-sink-csv-line-ends",
        ["line_terminator", "separator", "quote_char"],
        strings("line_terminator", &TERMINATORS),
        strings("separator", &[",", ";", "\t"]).leave_out(
            "the other separators",
            "the rule on `line_terminator` asks only whether it holds the separator, which these \
             show both ways",
        ),
        strings("quote_char", &["\"", "'"]).leave_out(
            "the other quote characters",
            "the rule on `line_terminator` asks only whether it holds the quote character, which \
             these show both ways",
        ),
        &known_of_the_line_ends(),
    );
}

/// The `null_value`s of the grid of the nulls.
const NULLS: [&str; 12] = [
    "", "NA", "1", "true", ",", ";", "a,b", "\n", "\r", "\"", "'", "x\"y",
];

#[derive(Default)]
struct Nulls {
    table: Option<DataFrame>,
    null: Option<String>,
    separator: Option<String>,
    quote: Option<String>,
    terminator: Option<String>,
    style: Option<Option<&'static str>>,
}

/// Three rows with a null in a column of each of several dtypes, and in the `String` `s` an empty
/// string beside it.
static NULLS_TABLE: LazyLock<DataFrame> = LazyLock::new(|| {
    let cast = |series: Series, dtype: DataType| series.cast(&dtype).expect("values of the dtype");
    let strings: StringChunked = [Some("a"), None, Some("")].into_iter().collect();
    let columns: Vec<Column> = vec![
        Series::new("n".into(), [Some(1_i64), None, Some(2)]).into(),
        strings.with_name("s".into()).into_series().into(),
        Series::new("f".into(), [None, Some(1.5), None]).into(),
        Series::new("b".into(), [Some(true), None, Some(false)]).into(),
        cast(
            Series::new("d".into(), [None, Some(18_263_i32), None]),
            DataType::Date,
        )
        .into(),
    ];
    DataFrame::new(3, columns).expect("columns of three rows")
});

#[test]
fn each_null_value_of_sink_csv_is_what_polars_writes() {
    let name = "writer-sink-csv-nulls";
    let folder =
        Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), name).expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let tables = Choices::of(
        "table",
        [
            ("three rows", NULLS_TABLE.clone()),
            ("no row", NULLS_TABLE.clear()),
        ],
    );
    let verdicts = Grid::<Nulls>::new(name)
        .axis(tables, |point, table| point.table = Some(table.clone()))
        .axis(
            strings("null_value", &NULLS).leave_out(
                "another string",
                "the rule asks whether the string holds the quote character, the separator or a \
                 line end, which the axis shows both ways, and Polars writes it as it is",
            ),
            |point, value| point.null = Some(value.clone()),
        )
        .axis(
            strings("separator", &[",", ";"]).leave_out(
                "the other separators",
                "the rule on `null_value` asks only whether it holds the separator, which these \
                 show both ways",
            ),
            |point, value| point.separator = Some(value.clone()),
        )
        .axis(
            strings("quote_char", &["\"", "'"]).leave_out(
                "the other quote characters",
                "the rule on `null_value` asks only whether it holds the quote character, which \
                 these show both ways",
            ),
            |point, value| point.quote = Some(value.clone()),
        )
        .axis(
            strings("line_terminator", &["\n", ";\n"]).leave_out(
                "the other line terminators",
                "the rule on `null_value` asks only whether it holds one of its characters, which \
                 `;` shows both ways",
            ),
            |point, value| point.terminator = Some(value.clone()),
        )
        .axis(Choices::of("quote_style", styles()), |point, style| {
            point.style = Some(*style);
        })
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let value = |value: &Option<String>| string(value.as_ref().expect("a value"));
            let call = styled(
                vec![
                    ("null_value", value(&point.null)),
                    ("separator", value(&point.separator)),
                    ("quote_char", value(&point.quote)),
                    ("line_terminator", value(&point.terminator)),
                ],
                point.style.expect("a style"),
            );
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(CSV, &folder, number, &call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_nulls(), 100);
}

/// The formats of the grid of the formats, by the parameter that takes each.
const FORMATS: [(&str, &[&str]); 3] = [
    (
        "date_format",
        &[
            "%Y%m%d", "%d/%m/%Y", "%F", "%D", "%e %b", "%Y,%m", "%Y;%m", "%Y\"", "%Y'", "%Y%%",
            "%Y%n", "%Y%t", "", "%H", "%Q",
        ],
    ),
    (
        "datetime_format",
        &[
            "%Y%m%dT%H%M%S",
            "%F %T",
            "%R",
            "%c",
            "%.3f",
            "%Y,%m",
            "%Y;%m",
            "%Y\"",
            "%Y'",
            "%Y%%",
            "%Y%n",
            "%Y%t",
            "%z",
        ],
    ),
    (
        "time_format",
        &[
            "%H%M", "%T", "%R", "%r", "%H,%M", "%H;%M", "%H\"", "%H'", "%H%%", "%H%n", "%H%t", "%Y",
        ],
    ),
];

#[derive(Default)]
struct Formats {
    table: Option<DataFrame>,
    format: Option<(&'static str, &'static str)>,
    separator: Option<String>,
    quote: Option<String>,
    style: Option<Option<&'static str>>,
}

/// A `Date`, a `Datetime` and a `Time` of three rows, with a null in each.
static FORMATS_TABLE: LazyLock<DataFrame> = LazyLock::new(|| {
    let table = typed_table();
    DataFrame::new(
        3,
        ["d", "m", "t"]
            .iter()
            .map(|name| table.column(name).expect("a column").clone())
            .collect(),
    )
    .expect("columns of three rows")
});

#[test]
fn each_temporal_format_of_sink_csv_is_what_polars_writes() {
    let name = "writer-sink-csv-formats";
    let folder =
        Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), name).expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let formats = FORMATS
        .iter()
        .flat_map(|&(parameter, formats)| {
            formats
                .iter()
                .map(move |&format| (format!("{parameter}={format:?}"), (parameter, format)))
        })
        .collect::<Vec<_>>();
    let tables = Choices::of(
        "table",
        [
            ("three rows", FORMATS_TABLE.clone()),
            ("no row", FORMATS_TABLE.clear()),
        ],
    );
    let verdicts = Grid::<Formats>::new(name)
        .axis(tables, |point, table| point.table = Some(table.clone()))
        .axis(
            Choices::of("format", formats).leave_out(
                "the other specifiers of a time zone, such as `%:z` and `%+`",
                "Polars formats a naive `Datetime` with none of them; the grid of the zoned \
                 formats crosses each one that chrono writes on a `Datetime` with a time zone",
            ),
            |point, format| point.format = Some(*format),
        )
        .axis(
            strings("separator", &[",", ";", "\t", ":", "/", " ", "%"]),
            |point, value| point.separator = Some(value.clone()),
        )
        .axis(strings("quote_char", &["\"", "'", "%"]), |point, value| {
            point.quote = Some(value.clone());
        })
        .axis(Choices::of("quote_style", styles()), |point, style| {
            point.style = Some(*style);
        })
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let (parameter, format) = point.format.expect("a format");
            let value = |value: &Option<String>| string(value.as_ref().expect("a value"));
            let call = styled(
                vec![
                    (parameter, string(format)),
                    ("separator", value(&point.separator)),
                    ("quote_char", value(&point.quote)),
                ],
                point.style.expect("a style"),
            );
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(CSV, &folder, number, &call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_formats(), 100);
}

/// The formats of the grid of the zoned formats: each specifier of a time zone that chrono
/// writes, and `%+`, which writes `:`, `-`, `+` and `T` beside them, with texts that hold a quote
/// character, a separator or a line end.
const ZONED_FORMATS: [&str; 11] = [
    "%z", "%:z", "%::z", "%:::z", "%Z", "%+", "%Y%z", "%z,%Y", "%z\"", "%z%n", "%F %T %Z",
];

/// A `Datetime` of a time zone whose offset from UTC is not a whole number of hours, with a null.
static ZONED_TABLE: LazyLock<DataFrame> = LazyLock::new(|| {
    let zone = TimeZone::opt_try_new(Some("Asia/Kolkata")).expect("a time zone of the database");
    let column = Series::new("z".into(), [Some(1_577_934_245_000_000_i64), None, Some(0)])
        .cast(&DataType::Datetime(TimeUnit::Microseconds, zone))
        .expect("values of the dtype");
    DataFrame::new(3, vec![column.into()]).expect("a column of three rows")
});

#[derive(Default)]
struct Zoned {
    table: Option<DataFrame>,
    format: Option<&'static str>,
    separator: Option<String>,
    quote: Option<String>,
    style: Option<Option<&'static str>>,
}

#[test]
fn each_format_of_a_zoned_datetime_of_sink_csv_is_what_polars_writes() {
    let name = "writer-sink-csv-zoned-formats";
    let folder =
        Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), name).expect("a folder of this run");
    let numbers = AtomicUsize::new(0);
    let formats = ZONED_FORMATS
        .iter()
        .map(|&format| (format!("datetime_format={format:?}"), format))
        .collect::<Vec<_>>();
    let tables = Choices::of(
        "table",
        [
            ("three rows", ZONED_TABLE.clone()),
            ("no row", ZONED_TABLE.clear()),
        ],
    );
    let verdicts = Grid::<Zoned>::new(name)
        .axis(tables, |point, table| point.table = Some(table.clone()))
        .axis(
            Choices::of("format", formats).leave_out(
                "the specifiers of a date and a time alone",
                "the rules read the format whatever the time zone of its column, and the grid of \
                 the formats crosses formats of them on a naive `Datetime`",
            ),
            |point, format| point.format = Some(*format),
        )
        .axis(
            strings("separator", &[",", ";", "\t", ":", " "]),
            |point, value| point.separator = Some(value.clone()),
        )
        .axis(strings("quote_char", &["\"", "'"]), |point, value| {
            point.quote = Some(value.clone());
        })
        .axis(Choices::of("quote_style", styles()), |point, style| {
            point.style = Some(*style);
        })
        .judge(|point| {
            let table = point.table.as_ref().expect("a table");
            let value = |value: &Option<String>| string(value.as_ref().expect("a value"));
            let call = styled(
                vec![
                    ("datetime_format", string(point.format.expect("a format"))),
                    ("separator", value(&point.separator)),
                    ("quote_char", value(&point.quote)),
                ],
                point.style.expect("a style"),
            );
            let number = numbers.fetch_add(1, Ordering::Relaxed);
            let outcome = judge_cell(CSV, &folder, number, &call, table);
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known_of_the_zoned_formats(), 100);
}

/// The writers of the grid of the decimal comma: `decimal_comma` against a `quote_char` of `,`,
/// line terminators that hold it, the separator and `quote_style`.
fn comma_writers() -> Vec<(String, Call)> {
    let mut writers = Vec::new();
    for (comma_label, comma) in [
        ("unset", None),
        ("True", Some(true)),
        ("False", Some(false)),
    ] {
        for quote in ["\"", ","] {
            for terminator in ["\n", ",", ",1", "1,", ",\n"] {
                for separator in [";", "\t"] {
                    for (style_label, style) in styles() {
                        let mut arguments = vec![
                            ("quote_char", string(quote)),
                            ("line_terminator", string(terminator)),
                            ("separator", string(separator)),
                        ];
                        if let Some(comma) = comma {
                            arguments.push(("decimal_comma", flag(comma)));
                        }
                        writers.push((
                            format!(
                                "decimal_comma={comma_label}, quote_char={quote:?}, \
                                 line_terminator={terminator:?}, separator={separator:?}, \
                                 quote_style={style_label}"
                            ),
                            styled(arguments, style),
                        ));
                    }
                }
            }
        }
    }
    writers
}

#[test]
fn a_comma_that_numeric_values_write_under_decimal_comma_is_what_polars_writes() {
    let tables = Choices::of(
        "table",
        [
            ("three rows", FLOATS_TABLE.clone()),
            ("no row", FLOATS_TABLE.clear()),
        ],
    );
    hold_writers(
        "writer-sink-csv-decimal-comma",
        100,
        tables,
        calls(comma_writers()).leave_out(
            "a `separator` of `,`",
            "the grid of the floats crosses it with `decimal_comma`, and a `quote_char` or a \
             `line_terminator` of `,` is refused beside it whatever `decimal_comma` is",
        ),
        &known_of_the_decimal_comma(),
    );
}

/// The writers of the grid of the floats.
fn float_writers() -> Vec<(String, Call)> {
    let mut writers = Vec::new();
    let unset_or_boolean = [
        ("unset", None),
        ("True", Some(true)),
        ("False", Some(false)),
    ];
    for (scientific_label, scientific) in unset_or_boolean {
        for (comma_label, comma) in unset_or_boolean {
            for precision in [None, Some(0), Some(3)] {
                for separator in [",", ";"] {
                    for (style_label, style) in styles() {
                        let mut arguments = vec![("separator", string(separator))];
                        if let Some(scientific) = scientific {
                            arguments.push(("float_scientific", flag(scientific)));
                        }
                        if let Some(comma) = comma {
                            arguments.push(("decimal_comma", flag(comma)));
                        }
                        if let Some(precision) = precision {
                            arguments.push(("float_precision", Value::Integer(precision)));
                        }
                        writers.push((
                            format!(
                                "float_scientific={scientific_label}, decimal_comma={comma_label}, \
                                 float_precision={}, separator={separator:?}, \
                                 quote_style={style_label}",
                                precision.map_or_else(
                                    || "unset".to_owned(),
                                    |precision: i64| precision.to_string()
                                )
                            ),
                            styled(arguments, style),
                        ));
                    }
                }
            }
        }
    }
    writers
}

/// Floats of each notation, a null and a `Decimal`.
static FLOATS_TABLE: LazyLock<DataFrame> = LazyLock::new(|| {
    let decimals = Series::new("k".into(), ["1.25", "-3.00", "0.50"])
        .cast(&DataType::Decimal(10, 2))
        .expect("decimals of two places");
    let columns: Vec<Column> = vec![
        Series::new("f".into(), [Some(1.5), Some(-0.25), Some(1e20)]).into(),
        Series::new("g".into(), [None, Some(f64::NAN), Some(2.0)]).into(),
        Series::new("h".into(), [1.5_f32, 3.25, -8.0]).into(),
        Series::new("i".into(), [1.5_f32, -0.25, 4.0])
            .cast(&DataType::Float16)
            .expect("floats of half precision")
            .into(),
        decimals.into(),
    ];
    DataFrame::new(3, columns).expect("columns of three rows")
});

#[test]
fn each_notation_of_a_float_of_sink_csv_is_what_polars_writes() {
    let tables = Choices::of(
        "table",
        [
            ("three rows", FLOATS_TABLE.clone()),
            ("no row", FLOATS_TABLE.clear()),
        ],
    );
    hold_writers(
        "writer-sink-csv-floats",
        100,
        tables,
        calls(float_writers()),
        &known_of_the_floats(),
    );
}

/// A `Date` at the greatest day count, or a `Datetime` of milliseconds at the greatest value,
/// each past the calendar that Polars formats by.
fn deciding_values() -> Choices<DataFrame> {
    // The first and the last second of the calendar of chrono, each in a time zone at a whole hour
    // from UTC, so that the local time leaves the calendar.
    let outside = |second: i64, zone: &'static str| {
        (
            Series::new("".into(), [second * 1_000]),
            DataType::Datetime(
                TimeUnit::Milliseconds,
                TimeZone::opt_try_new(Some(zone)).expect("a zone of the database"),
            ),
        )
    };
    let (before, before_dtype) = outside(-96_465_292 * 86_400, "Etc/GMT+12");
    let (after, after_dtype) = outside(95_026_237 * 86_400 - 1, "Etc/GMT-14");
    let table = |name: &str, values: Series, dtype: DataType| {
        let column = values.cast(&dtype).expect("values of the dtype");
        DataFrame::new(1, vec![column.with_name(name.into()).into()]).expect("a column of one row")
    };
    Choices::of(
        "table",
        [
            (
                "a Date past the calendar",
                table("d", Series::new("".into(), [i32::MAX]), DataType::Date),
            ),
            (
                "a Datetime past the calendar",
                table(
                    "m",
                    Series::new("".into(), [i64::MAX]),
                    DataType::Datetime(TimeUnit::Milliseconds, None),
                ),
            ),
            // 1960-06-01 12:00:00 UTC, when the offset of `Africa/Monrovia` had seconds.
            (
                "a Datetime whose offset has seconds",
                table(
                    "m",
                    Series::new("".into(), [-302_443_200_000_000_i64]),
                    DataType::Datetime(
                        TimeUnit::Microseconds,
                        TimeZone::opt_try_new(Some("Africa/Monrovia"))
                            .expect("a zone of the database"),
                    ),
                ),
            ),
            (
                "a Datetime whose local time is before the calendar",
                table("m", before, before_dtype),
            ),
            (
                "a Datetime whose local time is after the calendar",
                table("m", after, after_dtype),
            ),
        ],
    )
    .leave_out(
        "a `Datetime` whose UTC value is past the calendar, of microseconds or nanoseconds, or \
         with a time zone",
        "microseconds are formatted as milliseconds are, Polars panics on such a value before \
         it applies a time zone, and no value of nanoseconds is past the calendar",
    )
    .leave_out(
        "a `Datetime` whose local time is outside the calendar, in `us`",
        "it is formatted as that of milliseconds is, and no value of nanoseconds is outside the \
         calendar",
    )
    .leave_out(
        "a `Datetime` whose offset has seconds, in `ms` or `ns`",
        "the offset is written as that of microseconds is",
    )
}

/// The writers of the values past the calendar.
fn value_writers() -> Choices<Call> {
    let absolute = |arguments| writer(NO_ENDING, arguments);
    Choices::of(
        "writer",
        [
            ("no option", absolute(Vec::new())),
            (
                "formats",
                absolute(vec![
                    ("date_format", string("%Y")),
                    ("datetime_format", string("%Y")),
                ]),
            ),
            (
                "quote_style=always",
                absolute(vec![("quote_style", choice("always"))]),
            ),
            (
                "compression=gzip",
                absolute(vec![("compression", choice("gzip"))]),
            ),
        ],
    )
}

#[test]
fn a_value_that_decides_the_file_is_what_polars_writes_or_panics_on() {
    hold_writers(
        "writer-sink-csv-values",
        20,
        deciding_values(),
        value_writers(),
        &known_of_the_values(),
    );
}

/// The lines of the values.
fn known_of_the_values() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of(
                "table",
                ["a Date past the calendar", "a Datetime past the calendar"],
            ),
            "Polars panics where it formats a `Date` or a `Datetime` outside the calendar; the \
             values decide it, and no rule judges them (#292)",
        )
        .saying_one_of(&["out-of-range date", "out-of-range datetime"]),
        Known::new(
            Kind::Unread,
            Pattern::new().is("table", "a Datetime whose offset has seconds"),
            "Polars writes the offset of a time zone in whole minutes, so a `Datetime` whose \
             offset has seconds, such as one of `Africa/Monrovia` before 1972, reads back as \
             another `Datetime`; the values decide it, and no rule judges them (#292)",
        )
        .saying("it reads back another table"),
        Known::new(
            Kind::Unread,
            Pattern::new().one_of(
                "table",
                [
                    "a Datetime whose local time is before the calendar",
                    "a Datetime whose local time is after the calendar",
                ],
            ),
            "the local time of each is outside the calendar of chrono, which Polars formats and \
             reads by: Polars writes it, and its CSV reader refuses it; the values decide it, and \
             no rule judges them (#292)",
        )
        .saying("could not parse"),
    ]
}

/// The labels of `characters` on an axis.
fn labels(characters: &[&str]) -> Vec<String> {
    characters
        .iter()
        .map(|&character| named(character))
        .collect()
}

/// The characters of one byte that the rule of the characters refuses.
const WRITTEN_BY_VALUES: [&str; 7] = ["1", "a", "+", "-", ".", "\n", "\r"];

/// Each `quote_style` under which Polars quotes no temporal value: the default, its word and
/// `"never"`.
const UNQUOTED: [&str; 3] = ["unset", "necessary", "never"];

/// Each `quote_style` but `"always"`, under which Polars quotes no null.
const NULLS_UNQUOTED: [&str; 4] = ["unset", "necessary", "non_numeric", "never"];

/// The labels of the columns of the grid of the dtypes whose dtype Polars writes the header of
/// with no row, and refuses a value of: a `Duration`, a `Binary`, an `Array`, a `Map` and an
/// extension dtype.
fn columns_of_no_csv_value() -> Vec<String> {
    files::every_dtype()
        .columns()
        .iter()
        .filter(|column| {
            matches!(
                column.dtype(),
                DataType::Duration(_)
                    | DataType::Binary
                    | DataType::Array(..)
                    | DataType::Map(..)
                    | DataType::Extension(..)
            )
        })
        .map(|column| format!("{} {}", column.name(), column.dtype()))
        .chain(
            [
                "array of width 0",
                MAP_OF_AN_EMPTY_STRUCT,
                EXTENSION_OF_AN_EMPTY_STRUCT,
            ]
            .map(str::to_owned),
        )
        .collect()
}

/// The column of the world whose name holds quote characters and a comma.
const QUOTED_NAME: &str = "document Datetime(time_unit='us', time_zone='Europe/Berlin')";

/// The lines of the dtypes.
fn known_of_the_dtypes() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .is("rows", "no row")
                .is("wrap", "in an Array"),
            "dageist refuses an `Array` whatever the rows are, stricter by design; Polars refuses \
             a value of one as it serializes it, so that it writes the file of a table with no row",
        )
        .saying("must not hold a `List`"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .is("rows", "no row")
                .is("wrap", "alone")
                .one_of("column", columns_of_no_csv_value()),
            "dageist refuses the dtype whatever the rows are, stricter by design; Polars refuses \
             a value of it as it serializes one, so that it writes the file of a table with no row",
        )
        .saying("must not hold a `List`"),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("rows", "no row")
                .is("writer", "include_header=False"),
            "with no header and no row the file holds no byte, which the reader refuses: the \
             table decides it",
        )
        .saying("empty CSV"),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .starts("column", QUOTED_NAME)
                .is("writer", "quote_char=\"'\""),
            "the name of the column holds the quote character, which Polars writes doubled and its \
             reader keeps doubled in the header, a Polars bug candidate (#292)",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .starts("column", QUOTED_NAME)
                .is("writer", "quote_style=never"),
            "`\"never\"` quotes no name of the header either, and the name of this column holds \
             the separator",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("wrap", "alone")
                .is("rows", "three rows")
                .is("writer", "quote_style=always")
                .one_of(
                    "column",
                    [
                        "c_String str",
                        "c_Time time",
                        "c_Null null",
                        "c_Enum enum",
                        "c_Categorical cat",
                        "c_Categorical_named cat",
                        "c_Enum_reversed enum",
                    ],
                ),
            "under `\"always\"` Polars writes a null as an empty field in quotes, which reads back \
             as an empty string, or as no value of the dtype, a Polars bug candidate (#292)",
        ),
    ]
}

/// The lines of the options.
fn known_of_the_options() -> Vec<Known<Kind>> {
    let gzip = |level: i64| format!("compression=gzip, compression_level={level}");
    let huge = [65_536, 1 << 32, i64::MAX].map(|precision| format!("float_precision={precision}"));
    let mut lines = vec![
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().is("table", "no column, no row"),
            "Polars writes a file of a table of zero columns that its reader refuses as empty; \
             dageist refuses the table (#292)",
        )
        .saying("must have a column"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "writer",
                [
                    "include_bom=None",
                    "check_extension=None",
                    "include_header=None",
                    "decimal_comma=None",
                    "maintain_order=None",
                    "mkdir=None",
                ],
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
            Kind::DageistRefusesOnly,
            Pattern::new()
                .one_of("table", ["no row", "no column, no row"])
                .one_of("writer", huge.clone()),
            "dageist refuses the precision whatever the table holds; Polars formats no float of a \
             table with no row, so it writes the file",
        )
        .saying("`float_precision` must be"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("table", "three rows")
                .is("writer", huge[0].clone()),
            "Polars formats a float with at most 65535 decimals and panics on more where a float \
             has a value; the rule refuses it before (#292)",
        )
        .saying("dageist refuses: the writer, float_precision"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("table", "three rows")
                .one_of("writer", [huge[1].clone(), huge[2].clone()]),
            "the floats of this precision are past the bound of the guard, so Polars is not asked",
        )
        .saying(write_size::HELD_BACK),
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
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "no row")
                .one_of("writer", ["include_header=False", "several options"]),
            "with no header and no row the file holds no field, which the reader refuses as empty: \
             the table decides it",
        )
        .saying("empty CSV"),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("writer", "quote_style=always"),
            "under `\"always\"` Polars writes a null as an empty field in quotes, which reads back \
             as no value of the dtype of a `Time` column, a Polars bug candidate (#292)",
        ),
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

/// The lines of the characters.
fn known_of_the_characters() -> Vec<Known<Kind>> {
    let reason = "dageist refuses a line end, a letter, a digit, `+`, `-` and `.` whatever the \
                  table holds, since numeric values, dates and line ends can write them unquoted; \
                  Polars writes the file and does not check that it reads back (#292)";
    let mut lines = vec![
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().one_of("separator", labels(&WRITTEN_BY_VALUES)),
            reason,
        )
        .saying("the writer, separator: `separator` and `quote_char` of a CSV writer must not"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().one_of("quote_char", labels(&WRITTEN_BY_VALUES)),
            reason,
        )
        .saying("the writer, quote_char: `separator` and `quote_char` of a CSV writer must not"),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("quote_style", "never"),
            "`\"never\"` quotes no field, and the `String` holds the separator, the quote \
             character and line ends: the values decide it",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("separator", named(":"))
                .one_of("quote_style", ["unset", "necessary"]),
            "a `Datetime` writes `:` unquoted under these, so that its field splits at a `:` \
             separator: the values decide it",
        ),
    ];
    // Each byte that no rule refuses, given as both.
    for byte in [",", ";", "|", "\t", " ", ":", "%", "\"", "'"] {
        lines.push(
            Known::new(
                Kind::DageistRefusesOnly,
                Pattern::new()
                    .is("separator", named(byte))
                    .is("quote_char", named(byte)),
                "Polars does not check that the `quote_char` differs from the `separator`, and \
                 can write a file whose fields cannot be told apart; dageist refuses it (#292)",
            )
            .saying("must be two different bytes"),
        );
    }
    lines
}

/// The lines of the ends of lines.
fn known_of_the_line_ends() -> Vec<Known<Kind>> {
    // Each `line_terminator` that holds the separator or the quote character of its cell.
    let collides = |terminator: &str, parameter: &'static str, held: &str| {
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .is("line_terminator", named(terminator))
                .is(parameter, named(held)),
            "Polars writes a `line_terminator` as it is, and does not check that it holds neither \
             the `separator` nor the `quote_char`; dageist refuses it, also where the values or a \
             table with no row let the file read back (#292)",
        )
        .saying("`line_terminator` must not be empty")
    };
    vec![
        collides(";", "separator", ";"),
        collides(";\n", "separator", ";"),
        collides(",", "separator", ","),
        collides("\"", "quote_char", "\""),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().is("line_terminator", named("")),
            "Polars writes the rows of an empty `line_terminator` with nothing between them; \
             dageist refuses it, also on a table with no row (#292)",
        )
        .saying("`line_terminator` must not be empty"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().one_of("line_terminator", labels(&["x", "1"])),
            "dageist refuses a `line_terminator` of characters that values write alone, whatever \
             the table holds; Polars writes it, and the table and `quote_style` decide whether the \
             file reads back (#292)",
        )
        .saying("`line_terminator` must not be empty"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().one_of("line_terminator", labels(&["END", "+-."])),
            "dageist refuses a `line_terminator` of characters that values write alone, whatever \
             the table holds; Polars writes it, and a reader, which ends a line at one byte, keeps \
             the other bytes in a field or a name (#292)",
        )
        .saying("`line_terminator` must not be empty"),
        Known::new(
            Kind::Unread,
            Pattern::new().one_of("line_terminator", labels(&["|\n", "\n|", ";\n", "x\n"])),
            "the reader ends a line at one byte, so that the other byte of a terminator of two, \
             apart from `\\r\\n`, stays in a field or a name: the caller chooses it",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .one_of(
                    "line_terminator",
                    labels(&["\n", "\r\n", "\r", ";", ",", "\""]),
                )
                .is("quote_style", "never"),
            "`\"never\"` quotes no field, and the `String` holds the separator, the quote \
             character and line ends: the values decide it",
        ),
    ]
}

/// The lines of the nulls.
fn known_of_the_nulls() -> Vec<Known<Kind>> {
    let refused = |pattern: Pattern| {
        Known::new(
            Kind::DageistRefusesOnly,
            pattern,
            "Polars writes a `null_value` as it is, so that one that holds the quote character, the \
             separator or a line end can make other rows or fields where a null is written; dageist \
             refuses it, also on a table with no row and where the file reads back (#292)",
        )
        .saying("`null_value` must not hold")
    };
    let holding = |values: &[&str]| Pattern::new().one_of("null_value", labels(values));
    vec![
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .is("separator", named(";"))
                .is("line_terminator", named(";\n")),
            "Polars does not check that a `line_terminator` holds no `separator`; dageist refuses \
             it, also on a table with no row (#292)",
        )
        .saying("`line_terminator` must not be empty"),
        // The quote character, which no `quote_style` escapes there.
        refused(holding(&["\"", "x\"y"]).is("quote_char", named("\""))),
        refused(holding(&["'"]).is("quote_char", named("'"))),
        // The separator, a line end and a character of the terminator, unless all is quoted.
        refused(
            holding(&[",", "a,b"])
                .is("separator", named(","))
                .one_of("quote_style", NULLS_UNQUOTED),
        ),
        refused(
            holding(&[";"])
                .is("separator", named(";"))
                .one_of("quote_style", NULLS_UNQUOTED),
        ),
        refused(holding(&["\n", "\r"]).one_of("quote_style", NULLS_UNQUOTED)),
        refused(
            holding(&[";"])
                .is("line_terminator", named(";\n"))
                .one_of("quote_style", NULLS_UNQUOTED),
        ),
        Known::new(
            Kind::Unread,
            Pattern::new().is("line_terminator", named(";\n")),
            "the reader ends a line at one byte, `\\n`, so that the `;` of the terminator stays in \
             a field or a name: the caller chooses it",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("line_terminator", named("\n"))
                .one_of("null_value", labels(&["1", "true"])),
            "a `null_value` that equals a value reads that value back as a null: the values \
             decide it",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("line_terminator", named("\n"))
                .is("null_value", named(""))
                .is("quote_style", "always"),
            "under `\"always\"` Polars writes a null as an empty field in quotes, so that a null \
             reads back as an empty string beside the empty string of `s`, a Polars bug candidate \
             (#292)",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("line_terminator", named("\n"))
                .is("quote_style", "never"),
            "`\"never\"` does not quote an empty string, which then reads back as a null: the \
             values decide it",
        ),
    ]
}

/// The lines of the formats.
fn known_of_the_formats() -> Vec<Known<Kind>> {
    let of = |parameter: &str, written: &str| format!("{parameter}={written:?}");
    // The formats of each parameter whose text, the characters that it writes whatever the value
    // is, holds a character: by hand from what chrono documents for each specifier.
    let dates = |format: &str| of("date_format", format);
    let moments = |format: &str| of("datetime_format", format);
    let times = |format: &str| of("time_format", format);
    let holding = |separator: &str| -> Vec<String> {
        match separator {
            "\"" => vec![dates("%Y\""), moments("%Y\""), times("%H\"")],
            "'" => vec![dates("%Y'"), moments("%Y'"), times("%H'")],
            "%" => vec![dates("%Y%%"), moments("%Y%%"), times("%H%%")],
            "," => vec![dates("%Y,%m"), moments("%Y,%m"), times("%H,%M")],
            ";" => vec![dates("%Y;%m"), moments("%Y;%m"), times("%H;%M")],
            "\t" => vec![dates("%Y%t"), moments("%Y%t"), times("%H%t")],
            "\n" => vec![dates("%Y%n"), moments("%Y%n"), times("%H%n")],
            "/" => vec![dates("%d/%m/%Y"), dates("%D")],
            " " => vec![dates("%e %b"), moments("%F %T"), moments("%c"), times("%r")],
            ":" => vec![
                moments("%F %T"),
                moments("%R"),
                moments("%c"),
                times("%T"),
                times("%R"),
                times("%r"),
            ],
            other => panic!("no formats that hold {other:?}"),
        }
    };
    let refused = |pattern: Pattern| {
        Known::new(
            Kind::DageistRefusesOnly,
            pattern,
            "Polars escapes no temporal value and quotes one under `\"always\"` and \
             `\"non_numeric\"` alone; dageist refuses a format whose text holds the quote \
             character, and under another `quote_style` one whose text holds the separator or a \
             line end, also on a table with no row (#292)",
        )
        .saying("must not write the `quote_char`")
    };
    let mut lines = Vec::new();
    for quote in ["\"", "'", "%"] {
        lines.push(refused(
            Pattern::new()
                .is("quote_char", named(quote))
                .one_of("format", holding(quote)),
        ));
    }
    for separator in [",", ";", "\t", ":", "/", " ", "%"] {
        lines.push(refused(
            Pattern::new()
                .is("separator", named(separator))
                .one_of("format", holding(separator))
                .one_of("quote_style", UNQUOTED),
        ));
    }
    lines.push(refused(
        Pattern::new()
            .one_of("format", holding("\n"))
            .one_of("quote_style", UNQUOTED),
    ));
    lines.extend([
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .is("separator", named("%"))
                .is("quote_char", named("%")),
            "Polars does not check that the `quote_char` differs from the `separator`; dageist \
             refuses it (#292)",
        )
        .saying("must be two different bytes"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("table", "three rows").one_of(
                "format",
                [dates("%H"), dates("%Q"), moments("%z"), times("%Y")],
            ),
            "Polars refuses a format that it cannot write a value of the column by; the walk \
             reads no format against a dtype (#259)",
        )
        .saying("cannot format"),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("quote_style", "always"),
            "under `\"always\"` Polars writes a null as an empty field in quotes, which reads back \
             as no value of a temporal dtype, or as an empty string where the column is read as \
             `String`, a Polars bug candidate (#292)",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("separator", named(":"))
                .one_of("quote_style", UNQUOTED),
            "a `Datetime` or a `Time` of its default format writes `:` unquoted under these, so \
             that its field splits at a `:` separator: the values decide it",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("format", dates(""))
                .one_of("quote_style", UNQUOTED),
            "an empty `date_format` writes each date as an empty field, which reads back as a \
             null: the caller chooses it",
        ),
    ]);
    lines
}

/// The lines of the zoned formats.
fn known_of_the_zoned_formats() -> Vec<Known<Kind>> {
    let of = |format: &str| format!("datetime_format={format:?}");
    let refused = |pattern: Pattern| {
        Known::new(
            Kind::DageistRefusesOnly,
            pattern,
            "Polars escapes no temporal value and quotes one under `\"always\"` and \
             `\"non_numeric\"` alone; dageist refuses a format whose text holds the quote \
             character, and under another `quote_style` one whose text holds the separator or a \
             line end, also on a table with no row (#292)",
        )
        .saying("must not write the `quote_char`")
    };
    vec![
        refused(
            Pattern::new()
                .is("format", of("%z\""))
                .is("quote_char", named("\"")),
        ),
        refused(
            Pattern::new()
                .is("format", of("%z,%Y"))
                .is("separator", named(","))
                .one_of("quote_style", UNQUOTED),
        ),
        refused(
            Pattern::new()
                .is("format", of("%z%n"))
                .one_of("quote_style", UNQUOTED),
        ),
        refused(
            Pattern::new()
                .is("format", of("%F %T %Z"))
                .one_of("separator", labels(&[" ", ":"]))
                .one_of("quote_style", UNQUOTED),
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("quote_style", "always"),
            "under `\"always\"` Polars writes a null as an empty field in quotes, which reads back \
             as an empty string and not a null, a Polars bug candidate (#292)",
        ),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .is("separator", named(":"))
                .one_of("format", [of("%:z"), of("%::z"), of("%+")])
                .one_of("quote_style", UNQUOTED),
            "the specifier writes `:` of the value unquoted under these, so that its field splits \
             at a `:` separator: the values decide it",
        ),
    ]
}

/// The lines of the decimal comma.
fn known_of_the_decimal_comma() -> Vec<Known<Kind>> {
    // The labels of the writers of `decimal_comma` as `commas` and `quote_char` as `quote`, with
    // each `line_terminator` of `terminators`.
    let writers = |commas: &[&str], quote: &str, terminators: &[&str]| -> Vec<String> {
        commas
            .iter()
            .flat_map(|comma| {
                terminators.iter().map(move |terminator| {
                    format!(
                        "decimal_comma={comma}, quote_char={quote:?}, \
                         line_terminator={terminator:?},"
                    )
                })
            })
            .collect()
    };
    vec![
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().contains_one_of("writer", ["decimal_comma=True, quote_char=\",\""]),
            "a float with a decimal comma holds the quote character `,` there, and Polars writes it \
             unescaped; dageist refuses it, also on a table with no row (#292)",
        )
        .saying("the writer, quote_char: `separator` and `quote_char` of a CSV writer must not"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .contains_one_of("writer", writers(&["True"], "\"", &[",", ",1", "1,"])),
            "dageist refuses a `line_terminator` of characters that numeric values write alone, `,` \
             among them under `decimal_comma`, also on a table with no row (#292)",
        )
        .saying("`line_terminator` must not be empty"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new().contains_one_of(
                "writer",
                writers(&["unset", "False"], ",", &[",", ",1", "1,", ",\n"]),
            ),
            "Polars writes a `line_terminator` that holds the `quote_char` as it is; dageist \
             refuses it, also on a table with no row (#292)",
        )
        .saying("`line_terminator` must not be empty"),
        Known::new(
            Kind::Unread,
            Pattern::new().contains_one_of(
                "writer",
                writers(&["unset", "True", "False"], "\"", &[",1", "1,", ",\n"]),
            ),
            "the reader ends a line at one byte, so that the other byte of a terminator of two \
             stays in a field or a name: the caller chooses it",
        ),
    ]
}

/// The lines of the floats.
fn known_of_the_floats() -> Vec<Known<Kind>> {
    let repeats = "float_scientific=True, decimal_comma=True, float_precision=unset";
    vec![
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .is("table", "no row")
                .contains_one_of("writer", [repeats]),
            "dageist refuses the two without a precision whatever the table holds; Polars writes \
             no float of a table with no row",
        )
        .saying("`float_precision` must be set where"),
        Known::new(
            Kind::DageistRefusesOnly,
            Pattern::new()
                .is("table", "three rows")
                .contains_one_of("writer", [repeats]),
            "Polars writes each float after the text of the floats before it there, so that the \
             file holds other values than the table, a bug of the Polars that dageist builds, \
             fixed on Polars' main (#292); dageist refuses it",
        )
        .saying("`float_precision` must be set where"),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .contains_one_of("writer", ["float_precision=0"]),
            "a precision of zero decimals writes each float rounded to an integer, so the file \
             holds other values than the table: the caller chooses it",
        )
        .saying("it reads back another table"),
        Known::new(
            Kind::Unread,
            Pattern::new()
                .is("table", "three rows")
                .contains_one_of("writer", ["decimal_comma=True"])
                .contains_one_of("writer", ["separator=\",\", quote_style=never"]),
            "`\"never\"` leaves a float or a `Decimal` with a decimal comma unquoted, so that the \
             comma splits its field at a `,` separator: the caller chooses it",
        )
        .saying("found more fields"),
    ]
}
