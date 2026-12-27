//! The value tests of `LazyFrame.sink_ndjson`: the text of the file that it writes, with each
//! codec, and the options of the plan as Python's wrapper and binding give them. Each expected
//! line is written by hand from the rows of [`rows`], and is what Python Polars 2.2.0 writes of
//! those rows.

use std::fs::{self, File};
use std::path::PathBuf;

use polars::io::ExternalCompression;
use polars::io::ndjson::NDJsonWriterOptions;
use polars::lazy::dsl::{DslPlan, FileWriteFormat, SinkTarget, SinkType, UnifiedSinkArgs};
use polars::prelude::{
    Column, DataFrame, DataType, IntoLazy, IntoSeries, LazyFrame, NamedFrom, Series, StructChunked,
    TimeUnit, TimeZone,
};

use crate::catalog::{Argument, Arguments, Build};

use super::build::builder_for;
use super::csv_writers::decompressed;

/// A path of its own for a file of the test.
fn a_path() -> PathBuf {
    std::env::temp_dir().join(format!(
        "dageist-ndjson-writer-value-{}-{:?}.ndjson",
        std::process::id(),
        std::thread::current().id()
    ))
}

/// Three rows: an `Int64` `n`, a `String` `s`, a `Float64` `f`, a `Date` `d` of the days 18263 and
/// -1 of the Unix epoch, a naive `Datetime` of microseconds `m` and one of milliseconds in `UTC`
/// `z` at 03:04:05 of 2020-01-02, a `Time` `t`, a `Duration` of milliseconds `u`, a
/// `Decimal(10, 2)` `c`, a `List` `l` and a `Struct` `st`.
fn rows() -> DataFrame {
    const SECONDS: i64 = 3 * 3600 + 4 * 60 + 5;
    const MOMENT: i64 = 18_263 * 86_400 + SECONDS;
    let column = |name: &str, values: Series, dtype: DataType| -> Column {
        values
            .with_name(name.into())
            .cast(&dtype)
            .expect("values of the dtype")
            .into()
    };
    let structs = StructChunked::from_series(
        "st".into(),
        3,
        [Series::new("x".into(), [Some(1_i64), None, Some(3)])].iter(),
    )
    .expect("a struct")
    .into_series();
    let lists = Series::new(
        "l".into(),
        [
            Some(Series::new("".into(), [Some(1_i64), None])),
            Some(Series::new_empty("".into(), &DataType::Int64)),
            None,
        ],
    );
    let columns = vec![
        Series::new("n".into(), [Some(3_i64), None, Some(-1)]).into(),
        Series::new("s".into(), [Some("a\"b\n\u{1}é"), Some(""), None]).into(),
        Series::new("f".into(), [1.5, f64::NAN, f64::NEG_INFINITY]).into(),
        column(
            "d",
            Series::new("".into(), [Some(18_263_i32), None, Some(-1)]),
            DataType::Date,
        ),
        column(
            "m",
            Series::new("".into(), [Some(MOMENT * 1_000_000), None, Some(1)]),
            DataType::Datetime(TimeUnit::Microseconds, None),
        ),
        column(
            "z",
            Series::new("".into(), [Some(MOMENT * 1_000), None, None]),
            DataType::Datetime(TimeUnit::Milliseconds, Some(TimeZone::UTC)),
        ),
        column(
            "t",
            Series::new("".into(), [Some(SECONDS * 1_000_000_000), None, Some(1)]),
            DataType::Time,
        ),
        column(
            "u",
            Series::new("".into(), [Some(90_061_001_i64), None, Some(-5)]),
            DataType::Duration(TimeUnit::Milliseconds),
        ),
        column(
            "c",
            Series::new("".into(), [Some(3_i64), None, Some(-1)]),
            DataType::Decimal(10, 2),
        ),
        lists.into(),
        structs.into(),
    ];
    DataFrame::new(3, columns).expect("columns of three rows")
}

/// Each row of [`rows`] as a line: a `NaN` and an infinity as `null`, a naive `Datetime` with a
/// space and one in a time zone as RFC 3339, a `Duration` in ISO 8601 and a `Decimal` as a string.
const LINES: &str = concat!(
    r#"{"n":3,"s":"a\"b\n\u0001é","f":1.5,"d":"2020-01-02","m":"2020-01-02 03:04:05","#,
    r#""z":"2020-01-02T03:04:05+00:00","t":"03:04:05","u":"PT90061.001S","c":"3.00","#,
    r#""l":[1,null],"st":{"x":1}}"#,
    "\n",
    r#"{"n":null,"s":"","f":null,"d":null,"m":null,"z":null,"t":null,"u":null,"c":null,"#,
    r#""l":[],"st":{"x":null}}"#,
    "\n",
    r#"{"n":-1,"s":null,"f":null,"d":"1969-12-31","m":"1970-01-01 00:00:00.000001","z":null,"#,
    r#""t":"00:00:00.000000001","u":"-PT0.005S","c":"-1.00","l":null,"st":{"x":3}}"#,
    "\n",
);

/// Builds the write of `table` into `file` with `given` beside `path`.
fn build_of(
    table: DataFrame,
    file: File,
    given: Vec<(&'static str, Argument)>,
) -> Result<LazyFrame, String> {
    let entry = dageist_catalog::entry("LazyFrame.sink_ndjson").expect("the writer entry");
    let Build::Writer(build) = builder_for(entry) else {
        panic!("the builder of a writer entry writes a file");
    };
    // The builder writes the opened file, whatever its arguments' path says.
    let path = ("path", Argument::Path("not/written.ndjson".to_owned()));
    let arguments = Arguments::for_entry(entry, std::iter::once(path).chain(given))
        .expect("arguments of the entry");
    build(file, table.lazy(), &arguments).map_err(|error| error.to_string())
}

fn build(file: File, given: Vec<(&'static str, Argument)>) -> Result<LazyFrame, String> {
    build_of(rows(), file, given)
}

/// Writes `table` with `given` into a file and gives its bytes.
fn written_of(table: DataFrame, given: Vec<(&'static str, Argument)>) -> Vec<u8> {
    let path = a_path();
    let file = File::create(&path).expect("a new file");
    let plan = build_of(table, file, given).expect("the plan");
    let collected = plan.collect();
    let bytes = fs::read(&path);
    fs::remove_file(&path).expect("the file is removed");
    collected.expect("the write");
    bytes.expect("the written file")
}

fn written(given: Vec<(&'static str, Argument)>) -> Vec<u8> {
    written_of(rows(), given)
}

fn choice(word: &str) -> Argument {
    Argument::Choice(word.to_owned())
}

fn integer(value: i64) -> Argument {
    Argument::Integer(value)
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("UTF-8 text")
}

#[test]
fn a_writer_writes_each_row_as_a_line_of_json() {
    assert_eq!(text(written(Vec::new())), LINES);
    for given in [
        ("compression", choice("uncompressed")),
        ("maintain_order", Argument::Boolean(Some(true))),
        ("check_extension", Argument::Boolean(Some(false))),
        ("compression_level", integer(9)),
    ] {
        let name = given.0;
        assert_eq!(text(written(vec![given])), LINES, "{name}");
    }
    // A table of no row writes an empty file, and one of no column writes `{}` for each row.
    assert!(written_of(rows().clear(), Vec::new()).is_empty());
    let no_column = DataFrame::new(2, Vec::new()).expect("no column");
    assert_eq!(text(written_of(no_column, Vec::new())), "{}\n{}\n");
}

#[test]
fn each_word_of_compression_writes_the_lines_compressed() {
    let level = |word: &str, level: Option<i64>| {
        let mut given = vec![("compression", choice(word))];
        if let Some(level) = level {
            given.push(("compression_level", integer(level)));
        }
        written(given)
    };
    for (word, magic) in [
        ("gzip", &[0x1f, 0x8b][..]),
        ("zstd", &[0x28, 0xb5, 0x2f, 0xfd][..]),
    ] {
        let bytes = level(word, None);
        assert!(bytes.starts_with(magic), "{word}: {bytes:?}");
        assert_eq!(decompressed(&bytes), LINES.as_bytes(), "{word}");
    }
    // A `gzip` level of 0 stores the text, and is longer than the level 9, which compresses it.
    assert!(level("gzip", Some(0)).len() > level("gzip", Some(9)).len());
    // The level of `zstd` sets the window, which the header of its frame holds.
    assert_ne!(level("zstd", Some(1))[..6], level("zstd", Some(19))[..6]);
}

/// The options of the file and of the sink, as Python's wrapper and binding give them.
#[test]
fn each_option_of_the_plan_reaches_polars_as_python_gives_it() {
    let options = |given: Vec<(&'static str, Argument)>| {
        let path = a_path();
        let file = File::create(&path).expect("a new file");
        fs::remove_file(&path).expect("the file is removed");
        let plan = build(file, given).expect("the plan of the write");
        let DslPlan::Sink {
            payload: SinkType::File(sink),
            ..
        } = &plan.logical_plan
        else {
            panic!("a plan that writes one file: {:?}", plan.logical_plan);
        };
        assert!(matches!(sink.target, SinkTarget::Dyn(_)), "an opened file");
        let FileWriteFormat::NDJson(written) = &sink.file_format else {
            panic!("a file of JSON lines: {:?}", sink.file_format);
        };
        (*written, sink.unified_sink_args.clone())
    };
    let (file, sink) = options(Vec::new());
    assert_eq!(
        file,
        NDJsonWriterOptions {
            compression: ExternalCompression::Uncompressed,
            check_extension: true,
        }
    );
    assert_eq!(sink, UnifiedSinkArgs::default());
    let (file, sink) = options(vec![
        ("compression", choice("gzip")),
        ("compression_level", integer(4_294_967_295)),
        ("check_extension", Argument::Boolean(Some(false))),
        ("maintain_order", Argument::Boolean(Some(false))),
        ("mkdir", Argument::Boolean(Some(true))),
    ]);
    assert_eq!(
        file,
        NDJsonWriterOptions {
            compression: ExternalCompression::Gzip {
                level: Some(u32::MAX)
            },
            check_extension: false,
        }
    );
    assert!(!sink.maintain_order && sink.mkdir, "{sink:?}");
}

/// What Python refuses is refused at the build.
#[test]
fn an_argument_that_python_refuses_is_refused_at_the_build() {
    for (name, argument, names) in [
        (
            "compression_level",
            integer(-1),
            "`compression_level` takes",
        ),
        (
            "compression_level",
            integer(1 << 32),
            "`compression_level` takes",
        ),
        (
            "check_extension",
            Argument::Boolean(None),
            "`check_extension` takes",
        ),
        (
            "maintain_order",
            Argument::Boolean(None),
            "`maintain_order` takes",
        ),
        ("mkdir", Argument::Boolean(None), "`mkdir` takes"),
    ] {
        let path = a_path();
        let file = File::create(&path).expect("a new file");
        fs::remove_file(&path).expect("the file is removed");
        let message = build(file, vec![(name, argument)])
            .map(drop)
            .expect_err(name);
        assert!(message.contains(names), "{message}: {names}");
    }
}

/// A call with no `path` is refused at the build, as Python's `sink_ndjson` needs one.
#[test]
fn a_writer_without_a_path_is_refused_at_the_build() {
    let entry = dageist_catalog::entry("LazyFrame.sink_ndjson").expect("the writer entry");
    let Build::Writer(write) = builder_for(entry) else {
        panic!("the builder of a writer entry writes a file");
    };
    let path = a_path();
    let file = File::create(&path).expect("a new file");
    fs::remove_file(&path).expect("the file is removed");
    let arguments = Arguments::for_entry(entry, std::iter::empty()).expect("no argument");
    let message = write(file, rows().lazy(), &arguments)
        .map(drop)
        .expect_err("no path")
        .to_string();
    assert!(message.contains("`path`"), "{message}");
}
