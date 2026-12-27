//! The value tests of `LazyFrame.sink_csv`: the text of the file that it writes, with each option
//! that changes the text at a value on which the options give different text. Each expected text is
//! derived by hand from the rows of [`rows`] and from what Python's documentation of `sink_csv`
//! says of each option, and is what Python Polars 2.2.0 writes of those rows.

use std::fs::{self, File};
use std::path::PathBuf;

use polars::lazy::dsl::{DslPlan, FileWriteFormat, SinkTarget, SinkType, UnifiedSinkArgs};
use polars::prelude::{
    Column, DataFrame, DataType, IntoLazy, LazyFrame, NamedFrom, Series, TimeUnit,
};

use crate::catalog::{Argument, Arguments, Build};

use super::build::builder_for;

/// A path of its own for a file of the test.
fn a_path() -> PathBuf {
    std::env::temp_dir().join(format!(
        "dageist-csv-writer-value-{}-{:?}.csv",
        std::process::id(),
        std::thread::current().id()
    ))
}

/// Three rows of an `Int64` `n`, a `String` `s`, a `Float64` `f`, a `Date` `d`, a naive
/// `Datetime` of microseconds `m` and a `Time` `t`. The dates are the days 18263 and -1 of the
/// Unix epoch, and the `Datetime` and the `Time` are 03:04:05 of 2020-01-02.
fn rows() -> DataFrame {
    const SECONDS: i64 = 3 * 3600 + 4 * 60 + 5;
    let column = |name: &str, values: Series, dtype: DataType| -> Column {
        values
            .with_name(name.into())
            .cast(&dtype)
            .expect("values of the dtype")
            .into()
    };
    let columns = vec![
        Series::new("n".into(), [Some(3_i64), None, Some(1)]).into(),
        Series::new("s".into(), [Some("a,b"), Some(""), None]).into(),
        Series::new("f".into(), [1.5, -0.25, 1e20]).into(),
        column(
            "d",
            Series::new("".into(), [Some(18_263_i32), None, Some(-1)]),
            DataType::Date,
        ),
        column(
            "m",
            Series::new(
                "".into(),
                [Some((18_263 * 86_400 + SECONDS) * 1_000_000), None, None],
            ),
            DataType::Datetime(TimeUnit::Microseconds, None),
        ),
        column(
            "t",
            Series::new("".into(), [Some(SECONDS * 1_000_000_000), None, None]),
            DataType::Time,
        ),
    ];
    DataFrame::new(3, columns).expect("columns of three rows")
}

/// Builds the write of [`rows`] into `file` with `given` beside `path`.
fn build(file: File, given: Vec<(&'static str, Argument)>) -> Result<LazyFrame, String> {
    let entry = dageist_catalog::entry("LazyFrame.sink_csv").expect("the writer entry");
    let Build::Writer(build) = builder_for(entry) else {
        panic!("the builder of a writer entry writes a file");
    };
    // The builder writes the opened file, whatever its arguments' path says.
    let path = ("path", Argument::Path("not/written.csv".to_owned()));
    let arguments = Arguments::for_entry(entry, std::iter::once(path).chain(given))
        .expect("arguments of the entry");
    build(file, rows().lazy(), &arguments).map_err(|error| error.to_string())
}

/// Writes [`rows`] with `given` into a file and gives its bytes.
fn written(given: Vec<(&'static str, Argument)>) -> Vec<u8> {
    let path = a_path();
    let plan = build(File::create(&path).expect("a new file"), given).expect("the plan");
    let collected = plan.collect();
    let bytes = fs::read(&path);
    fs::remove_file(&path).expect("the file is removed");
    collected.expect("the write");
    bytes.expect("the written file")
}

/// The text of the file that [`rows`] with `given` writes.
fn text(given: Vec<(&'static str, Argument)>) -> String {
    String::from_utf8(written(given)).expect("UTF-8 text")
}

fn string(value: &str) -> Argument {
    Argument::String(value.to_owned())
}

fn integer(value: i64) -> Argument {
    Argument::Integer(value)
}

fn boolean(value: bool) -> Argument {
    Argument::Boolean(Some(value))
}

fn choice(word: &str) -> Argument {
    Argument::Choice(word.to_owned())
}

const DEFAULT: &str = "n,s,f,d,m,t\n\
    3,\"a,b\",1.5,2020-01-02,2020-01-02T03:04:05.000000,03:04:05.000000000\n\
    ,\"\",-0.25,,,\n\
    1,,1e+20,1969-12-31,,\n";

#[test]
fn a_writer_without_options_writes_the_text_of_python_defaults() {
    // A field that holds the separator is quoted, an empty string is quoted apart from a null,
    // and a null is the empty string.
    assert_eq!(text(Vec::new()), DEFAULT);
    // `None` of `float_scientific` leaves the notation to each value, as the default does, and so
    // do the defaults written.
    for given in [
        ("float_scientific", Argument::Boolean(None)),
        ("include_bom", boolean(false)),
        ("include_header", boolean(true)),
        ("separator", string(",")),
        ("line_terminator", string("\n")),
        ("quote_char", string("\"")),
        ("decimal_comma", boolean(false)),
        ("null_value", string("")),
        ("quote_style", choice("necessary")),
        ("compression", choice("uncompressed")),
        ("maintain_order", boolean(true)),
    ] {
        let name = given.0;
        assert_eq!(text(vec![given]), DEFAULT, "{name}");
    }
}

#[test]
fn each_option_of_the_text_writes_what_python_writes() {
    let expected = [
        (
            vec![("include_bom", boolean(true))],
            format!("\u{feff}{DEFAULT}"),
        ),
        (
            vec![("include_header", boolean(false))],
            DEFAULT
                .strip_prefix("n,s,f,d,m,t\n")
                .expect("the header")
                .to_owned(),
        ),
        (
            vec![("separator", string(";"))],
            "n;s;f;d;m;t\n\
             3;a,b;1.5;2020-01-02;2020-01-02T03:04:05.000000;03:04:05.000000000\n\
             ;\"\";-0.25;;;\n\
             1;;1e+20;1969-12-31;;\n"
                .to_owned(),
        ),
        (
            vec![("quote_char", string("'"))],
            DEFAULT.replace('"', "'"),
        ),
        (
            vec![("line_terminator", string("\r\n"))],
            DEFAULT.replace('\n', "\r\n"),
        ),
        (
            vec![("datetime_format", string("%d/%m/%Y %H"))],
            DEFAULT.replace("2020-01-02T03:04:05.000000", "02/01/2020 03"),
        ),
        (
            vec![("date_format", string("%Y%m%d"))],
            DEFAULT
                .replace(",2020-01-02,", ",20200102,")
                .replace("1969-12-31", "19691231"),
        ),
        (
            vec![("time_format", string("%H%M"))],
            DEFAULT.replace("03:04:05.000000000", "0304"),
        ),
        (
            vec![("float_scientific", boolean(true))],
            DEFAULT
                .replace(",1.5,", ",1.5e0,")
                .replace(",-0.25,", ",-2.5e-1,")
                .replace(",1e+20,", ",1e20,"),
        ),
        (
            vec![("float_scientific", boolean(false))],
            DEFAULT.replace(",1e+20,", ",100000000000000000000,"),
        ),
        // A float of one decimal, rounded to even, and written positionally.
        (
            vec![("float_precision", integer(1))],
            DEFAULT
                .replace(",-0.25,", ",-0.2,")
                .replace(",1e+20,", ",100000000000000000000.0,"),
        ),
        // A float that holds the separator is quoted.
        (
            vec![("decimal_comma", boolean(true))],
            DEFAULT
                .replace(",1.5,", ",\"1,5\",")
                .replace(",-0.25,", ",\"-0,25\",")
                .replace(",1e+20,", ",\"1e+20\","),
        ),
        (
            vec![
                ("decimal_comma", boolean(true)),
                ("float_precision", integer(1)),
                ("float_scientific", boolean(true)),
            ],
            DEFAULT
                .replace(",1.5,", ",\"1,5e0\",")
                .replace(",-0.25,", ",\"-2,5e-1\",")
                .replace(",1e+20,", ",\"1,0e20\","),
        ),
        (
            vec![("null_value", string("NA"))],
            "n,s,f,d,m,t\n\
             3,\"a,b\",1.5,2020-01-02,2020-01-02T03:04:05.000000,03:04:05.000000000\n\
             NA,\"\",-0.25,NA,NA,NA\n\
             1,NA,1e+20,1969-12-31,NA,NA\n"
                .to_owned(),
        ),
        (
            vec![("quote_style", choice("always"))],
            "\"n\",\"s\",\"f\",\"d\",\"m\",\"t\"\n\
             \"3\",\"a,b\",\"1.5\",\"2020-01-02\",\"2020-01-02T03:04:05.000000\",\"03:04:05.000000000\"\n\
             \"\",\"\",\"-0.25\",\"\",\"\",\"\"\n\
             \"1\",\"\",\"1e+20\",\"1969-12-31\",\"\",\"\"\n"
                .to_owned(),
        ),
        (
            vec![("quote_style", choice("non_numeric"))],
            "\"n\",\"s\",\"f\",\"d\",\"m\",\"t\"\n\
             3,\"a,b\",1.5,\"2020-01-02\",\"2020-01-02T03:04:05.000000\",\"03:04:05.000000000\"\n\
             ,\"\",-0.25,,,\n\
             1,,1e+20,\"1969-12-31\",,\n"
                .to_owned(),
        ),
        (
            vec![("quote_style", choice("never"))],
            DEFAULT.replace('"', ""),
        ),
    ];
    for (given, expected) in expected {
        let names: Vec<&str> = given.iter().map(|(name, _)| *name).collect();
        assert_eq!(text(given), expected, "{names:?}");
    }
}

/// The bytes that the compressed `bytes` hold.
#[expect(
    deprecated,
    reason = "Polars deprecates it for a large file, whose reader that replaces it takes a buffer \
              type that the adapter does not depend on"
)]
pub(super) fn decompressed(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    polars::io::utils::compression::maybe_decompress_bytes(bytes, &mut out)
        .expect("a compressed file")
        .to_vec()
}

#[test]
fn each_word_of_compression_writes_the_text_compressed() {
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
        assert_eq!(decompressed(&bytes), DEFAULT.as_bytes(), "{word}");
    }
    // A `gzip` level of 0 stores the text, and is longer than the level 9, which compresses it.
    assert!(level("gzip", Some(0)).len() > level("gzip", Some(9)).len());
    // The level of `zstd` sets the window, which the header of its frame holds.
    assert_ne!(level("zstd", Some(1))[..6], level("zstd", Some(19))[..6]);
}

/// The options that change the plan alone and no byte of the file.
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
        let FileWriteFormat::Csv(written) = &sink.file_format else {
            panic!("a CSV file: {:?}", sink.file_format);
        };
        (written.clone(), sink.unified_sink_args.clone())
    };
    let (file, sink) = options(Vec::new());
    assert_eq!(file.batch_size.get(), 1024);
    assert!(file.check_extension);
    assert_eq!(sink, UnifiedSinkArgs::default());
    let (file, sink) = options(vec![
        ("check_extension", boolean(false)),
        ("maintain_order", boolean(false)),
        ("mkdir", boolean(true)),
    ]);
    assert!(!file.check_extension);
    assert!(!sink.maintain_order && sink.mkdir, "{sink:?}");
}

/// What Python refuses is refused at the build.
#[test]
fn an_argument_that_python_refuses_is_refused_at_the_build() {
    for (name, argument, names) in [
        ("separator", string(""), "but is 0 bytes long"),
        ("separator", string("ab"), "but is 2 bytes long"),
        ("quote_char", string(""), "but is 0 bytes long"),
        ("quote_char", string("é"), "but is 2 bytes long"),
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
        ("float_precision", integer(-1), "`float_precision` takes"),
        (
            "include_bom",
            Argument::Boolean(None),
            "`include_bom` takes",
        ),
        (
            "include_header",
            Argument::Boolean(None),
            "`include_header` takes",
        ),
        (
            "check_extension",
            Argument::Boolean(None),
            "`check_extension` takes",
        ),
        (
            "decimal_comma",
            Argument::Boolean(None),
            "`decimal_comma` takes",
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

/// A call with no `path` is refused at the build, as Python's `sink_csv` needs one.
#[test]
fn a_writer_without_a_path_is_refused_at_the_build() {
    let entry = dageist_catalog::entry("LazyFrame.sink_csv").expect("the writer entry");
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
