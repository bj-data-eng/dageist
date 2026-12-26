//! The value tests of the writer entries: what `sink_parquet` hands Polars for each parameter, as
//! Python's `LazyFrame.sink_parquet` hands it, and what the file that it writes holds. The
//! expected options are derived from Python's wrapper and binding, and the expected contents of a
//! file by hand from the rows that the test writes and from what Python's documentation says of
//! each option.

use std::fs::{self, File};
use std::path::PathBuf;

use polars::io::SerReader;
use polars::io::parquet::write::{
    KeyValueMetadata, ParquetCompression, ParquetWriteOptions, StatisticsOptions,
};
use polars::lazy::dsl::{DslPlan, FileWriteFormat, SinkTarget, SinkType, UnifiedSinkArgs};
use polars::polars_utils::compression::{BrotliLevel, GzipLevel, ZstdLevel};
use polars::prelude::{DataFrame, IntoLazy, LazyFrame, ParquetReader, df};

use crate::catalog::{Argument, Arguments, Build};

use super::build::builder_for;

/// A path of its own for a file of the test.
fn a_path() -> PathBuf {
    std::env::temp_dir().join(format!(
        "dageist-writer-value-{}-{:?}.parquet",
        std::process::id(),
        std::thread::current().id()
    ))
}

/// The columns `n` and `s` of the tests, four rows.
fn four_rows() -> DataFrame {
    df!(
        "n" => [Some(3_i64), None, Some(1), Some(2)],
        "s" => [Some("c"), Some("a"), None, Some("b")],
    )
    .expect("columns of four rows")
}

/// Builds the write of [`four_rows`] into `file` with `given` beside `path`.
fn build(file: File, given: Vec<(&'static str, Argument)>) -> Result<LazyFrame, String> {
    let entry = dageist_catalog::entry("LazyFrame.sink_parquet").expect("the writer entry");
    let Build::Writer(build) = builder_for(entry) else {
        panic!("the builder of a writer entry writes a file");
    };
    // The builder writes the opened file, whatever its arguments' path says.
    let path = ("path", Argument::Path("not/written.parquet".to_owned()));
    let arguments = Arguments::for_entry(entry, std::iter::once(path).chain(given))
        .expect("arguments of the entry");
    build(file, four_rows().lazy(), &arguments).map_err(|error| error.to_string())
}

/// The options that the plan of the write of `given` holds: those of the file and of the sink.
fn options(given: Vec<(&'static str, Argument)>) -> (ParquetWriteOptions, UnifiedSinkArgs) {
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
    let FileWriteFormat::Parquet(written) = &sink.file_format else {
        panic!("a Parquet file: {:?}", sink.file_format);
    };
    ((**written).clone(), sink.unified_sink_args.clone())
}

/// Writes [`four_rows`] with `given` into a file and gives its bytes.
fn written(given: Vec<(&'static str, Argument)>) -> Vec<u8> {
    let path = a_path();
    let plan = build(File::create(&path).expect("a new file"), given).expect("the plan");
    let collected = plan.collect();
    let bytes = fs::read(&path);
    fs::remove_file(&path).expect("the file is removed");
    collected.expect("the write");
    bytes.expect("the written file")
}

fn choice(word: &str) -> Argument {
    Argument::Choice(word.to_owned())
}

fn integer(value: i64) -> Argument {
    Argument::Integer(value)
}

fn boolean(value: bool) -> Argument {
    Argument::Boolean(Some(value))
}

fn metadata(entries: &[(&str, &str)]) -> Argument {
    Argument::Pairs(
        entries
            .iter()
            .map(|(key, value)| {
                (
                    Argument::String((*key).to_owned()),
                    Argument::String((*value).to_owned()),
                )
            })
            .collect(),
    )
}

/// The statistics that Python's wrapper gives for `True`.
fn python_statistics() -> StatisticsOptions {
    let mut statistics = StatisticsOptions::empty();
    statistics.min_value = true;
    statistics.max_value = true;
    statistics.null_count = true;
    statistics
}

#[test]
fn a_writer_without_options_gives_polars_the_defaults_of_python() {
    let (file, sink) = options(Vec::new());
    assert_eq!(
        file,
        ParquetWriteOptions {
            compression: ParquetCompression::Zstd(None),
            statistics: python_statistics(),
            row_group_size: None,
            data_page_size: None,
            key_value_metadata: None,
            arrow_schema: None,
            compat_level: None,
            encryption: None,
        }
    );
    assert!(sink.maintain_order && !sink.mkdir, "{sink:?}");
    assert_eq!(sink, UnifiedSinkArgs::default());
    // An empty dict of metadata is none, as Python's wrapper gives it.
    assert_eq!(
        options(vec![("metadata", metadata(&[]))])
            .0
            .key_value_metadata,
        None
    );
}

#[test]
fn each_option_reaches_polars_as_python_gives_it() {
    let (file, sink) = options(vec![
        ("compression", choice("gzip")),
        ("compression_level", integer(9)),
        ("statistics", boolean(false)),
        ("row_group_size", integer(2)),
        ("data_page_size", integer(1)),
        ("maintain_order", boolean(false)),
        ("metadata", metadata(&[("source", "orders"), ("note", "")])),
        ("mkdir", boolean(true)),
    ]);
    assert_eq!(
        file.compression,
        ParquetCompression::Gzip(Some(GzipLevel::try_new(9).expect("a level")))
    );
    assert_eq!(file.statistics, StatisticsOptions::empty());
    assert_eq!(file.row_group_size, Some(2));
    assert_eq!(file.data_page_size, Some(1));
    assert_eq!(
        file.key_value_metadata,
        Some(KeyValueMetadata::from_static(vec![
            ("source".to_owned(), "orders".to_owned()),
            ("note".to_owned(), String::new()),
        ]))
    );
    assert!(!sink.maintain_order && sink.mkdir, "{sink:?}");
    let (file, sink) = options(vec![
        ("statistics", boolean(true)),
        ("maintain_order", boolean(true)),
        ("mkdir", boolean(false)),
    ]);
    assert_eq!(file.statistics, python_statistics());
    assert!(sink.maintain_order && !sink.mkdir, "{sink:?}");
}

#[test]
fn each_word_of_compression_is_the_codec_of_python_with_its_level() {
    let compression = |given: Vec<(&'static str, Argument)>| options(given).0.compression;
    for (word, codec) in [
        ("uncompressed", ParquetCompression::Uncompressed),
        ("snappy", ParquetCompression::Snappy),
        ("lz4", ParquetCompression::Lz4Raw),
        ("gzip", ParquetCompression::Gzip(None)),
        ("brotli", ParquetCompression::Brotli(None)),
        ("zstd", ParquetCompression::Zstd(None)),
    ] {
        assert_eq!(
            compression(vec![("compression", choice(word))]),
            codec,
            "{word}"
        );
    }
    let level = |word: &str, level: i64| {
        compression(vec![
            ("compression", choice(word)),
            ("compression_level", integer(level)),
        ])
    };
    assert_eq!(
        level("gzip", 0),
        ParquetCompression::Gzip(Some(GzipLevel::try_new(0).expect("a level")))
    );
    assert_eq!(
        level("brotli", 11),
        ParquetCompression::Brotli(Some(BrotliLevel::try_new(11).expect("a level")))
    );
    assert_eq!(
        level("zstd", 22),
        ParquetCompression::Zstd(Some(ZstdLevel::try_new(22).expect("a level")))
    );
    // The default `compression` is `zstd`, which takes its level.
    assert_eq!(
        compression(vec![("compression_level", integer(19))]),
        ParquetCompression::Zstd(Some(ZstdLevel::try_new(19).expect("a level")))
    );
    // A codec that takes no level does not read it.
    assert_eq!(level("lz4", 100), ParquetCompression::Lz4Raw);
    assert_eq!(level("snappy", -1), ParquetCompression::Snappy);
}

#[test]
fn the_file_holds_the_rows_of_the_table_with_the_options_of_the_writer() {
    let read = |bytes: Vec<u8>| {
        let path = a_path();
        fs::write(&path, &bytes).expect("the bytes");
        let file = File::open(&path).expect("the file");
        fs::remove_file(&path).expect("the file is removed");
        let table = ParquetReader::new(file.try_clone().expect("a second handle"))
            .finish()
            .expect("the rows");
        let metadata = ParquetReader::new(file)
            .get_metadata()
            .expect("the metadata")
            .clone();
        (table, metadata)
    };
    let (table, meta) = read(written(Vec::new()));
    assert!(table.equals_missing(&four_rows()), "{table}");
    assert_eq!(meta.row_groups.len(), 1);
    for column in meta.row_groups[0].parquet_columns() {
        assert_eq!(format!("{:?}", column.compression()), "Ok(Zstd)");
    }
    // The statistics of `n`: its least value is 1, its greatest 3 and it holds one null.
    let n = &meta.row_groups[0].parquet_columns()[0];
    assert_eq!(n.null_count(), Some(1));
    let bounds = n.raw_bounds(&meta.footer_buf).expect("statistics");
    assert_eq!(bounds.min, Some(&1_i64.to_le_bytes()[..]));
    assert_eq!(bounds.max, Some(&3_i64.to_le_bytes()[..]));

    let (table, meta) = read(written(vec![
        ("compression", choice("gzip")),
        ("statistics", boolean(false)),
        ("row_group_size", integer(2)),
        ("metadata", metadata(&[("source", "orders")])),
    ]));
    assert!(table.equals_missing(&four_rows()), "{table}");
    let rows: Vec<usize> = meta
        .row_groups
        .iter()
        .map(|group| group.num_rows())
        .collect();
    assert_eq!(rows, [2, 2]);
    for column in meta
        .row_groups
        .iter()
        .flat_map(|group| group.parquet_columns())
    {
        assert_eq!(format!("{:?}", column.compression()), "Ok(Gzip)");
        assert_eq!(column.null_count(), None);
        assert!(column.raw_bounds(&meta.footer_buf).is_none());
    }
    let entries: Vec<(String, Option<String>)> = meta
        .key_value_metadata()
        .iter()
        .flatten()
        .filter(|entry| entry.key == "source")
        .map(|entry| (entry.key.clone(), entry.value.clone()))
        .collect();
    assert_eq!(entries, [("source".to_owned(), Some("orders".to_owned()))]);
    // A page of at most one byte holds one value, and the pages' headers make a longer file.
    assert!(written(vec![("data_page_size", integer(1))]).len() > written(Vec::new()).len());
}

/// What Python refuses or writes as another value is refused at the build.
#[test]
fn an_argument_that_python_refuses_or_casts_is_refused_at_the_build() {
    let refused = |given: Vec<(&'static str, Argument)>| {
        let path = a_path();
        let file = File::create(&path).expect("a new file");
        fs::remove_file(&path).expect("the file is removed");
        build(file, given).map(drop).expect_err("refused")
    };
    let level = |word: &str, level: i64| {
        vec![
            ("compression", choice(word)),
            ("compression_level", integer(level)),
        ]
    };
    // Python casts these levels of `gzip` to a `UInt8` and writes another level, and the other
    // refusals are those of its binding. Polars names the range of the codec, not the parameter.
    let cast = "`compression_level` takes";
    for (given, names) in [
        (level("gzip", 256), cast),
        (level("gzip", -247), cast),
        (level("gzip", -256), cast),
        (level("gzip", 10), "valid compression range 0..=9"),
        (level("brotli", 12), "valid compression range 0..=11"),
        (level("brotli", -1), cast),
        (level("zstd", 0), "valid compression range 1..=22"),
        (level("zstd", 23), "valid compression range 1..=22"),
        (level("lz4", 1 << 31), cast),
        (level("zstd", i64::MIN), cast),
        (
            vec![("row_group_size", integer(-1))],
            "`row_group_size` takes",
        ),
        (
            vec![("data_page_size", integer(-1))],
            "`data_page_size` takes",
        ),
        (
            vec![("statistics", Argument::Boolean(None))],
            "`statistics` takes",
        ),
        (
            vec![("maintain_order", Argument::Boolean(None))],
            "`maintain_order` takes",
        ),
        (vec![("mkdir", Argument::Boolean(None))], "`mkdir` takes"),
    ] {
        let message = refused(given);
        assert!(message.contains(names), "{message}: {names}");
    }
}
