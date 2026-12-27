//! The value tests of `LazyFrame.sink_ipc`: the file that it writes, read back with its codec and
//! its record batches, and the options of the plan as Python's wrapper and binding give them.

use std::fs::{self, File};
use std::io::Cursor;
use std::path::PathBuf;

use polars::io::SerReader;
use polars::io::ipc::{IpcCompression, IpcReader, IpcWriterOptions};
use polars::lazy::dsl::{DslPlan, FileWriteFormat, SinkTarget, SinkType, UnifiedSinkArgs};
use polars::polars_utils::compression::ZstdLevel;
use polars::prelude::{
    CompatLevel, DataFrame, DataType, IntoLazy, LazyFrame, NamedFrom, Series, TimeUnit,
};

use crate::catalog::{Argument, Arguments, Build};

use super::build::builder_for;

/// A path of its own for a file of the test.
fn a_path() -> PathBuf {
    std::env::temp_dir().join(format!(
        "dageist-ipc-writer-value-{}-{:?}.arrow",
        std::process::id(),
        std::thread::current().id()
    ))
}

/// The rows of the tests: 1,000 rows of one string, long enough that a codec writes a frame, an
/// `Int64` `n` with nulls, a `Date` `d` and a `Categorical` `c`.
fn rows() -> DataFrame {
    let cast = |series: Series, dtype: DataType| series.cast(&dtype).expect("values of the dtype");
    let strings = vec!["dageist"; 1_000];
    let numbers: Vec<Option<i64>> = (0..1_000).map(|n| (n % 3 != 0).then_some(n)).collect();
    DataFrame::new(
        1_000,
        vec![
            Series::new("s".into(), strings.clone()).into(),
            Series::new("n".into(), numbers).into(),
            cast(
                Series::new("d".into(), vec![18_263_i32; 1_000]),
                DataType::Date,
            )
            .into(),
            cast(
                Series::new("m".into(), vec![1_i64; 1_000]),
                DataType::Datetime(TimeUnit::Milliseconds, None),
            )
            .into(),
            cast(
                Series::new("c".into(), strings),
                DataType::from_categories(polars::prelude::Categories::global()),
            )
            .into(),
        ],
    )
    .expect("columns of a thousand rows")
}

/// Builds the write of [`rows`] into `file` with `given` beside `path`.
fn build(file: File, given: Vec<(&'static str, Argument)>) -> Result<LazyFrame, String> {
    let entry = dageist_catalog::entry("LazyFrame.sink_ipc").expect("the writer entry");
    let Build::Writer(build) = builder_for(entry) else {
        panic!("the builder of a writer entry writes a file");
    };
    // The builder writes the opened file, whatever its arguments' path says.
    let path = ("path", Argument::Path("not/written.arrow".to_owned()));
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

/// The table that the file of `bytes` holds, each record batch a chunk of its own.
fn read(bytes: Vec<u8>) -> DataFrame {
    IpcReader::new(Cursor::new(bytes))
        .set_rechunk(false)
        .finish()
        .expect("a file that Polars reads")
}

fn choice(word: &str) -> Argument {
    Argument::Choice(word.to_owned())
}

/// Whether `bytes` holds `magic`, the number that begins each frame of a codec.
fn holds(bytes: &[u8], magic: [u8; 4]) -> bool {
    bytes.windows(4).any(|window| window == magic)
}

/// The magic numbers of an LZ4 frame and of a Zstandard frame, from the specification of each.
const LZ4: [u8; 4] = [0x04, 0x22, 0x4d, 0x18];
const ZSTD: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

#[test]
fn each_word_of_compression_writes_the_table_with_its_codec() {
    for (word, lz4, zstd) in [
        (None, false, false),
        (Some("uncompressed"), false, false),
        (Some("lz4"), true, false),
        (Some("zstd"), false, true),
    ] {
        let given = word.map(|word| vec![("compression", choice(word))]);
        let bytes = written(given.unwrap_or_default());
        // The magic number of an IPC file of Arrow.
        assert!(bytes.starts_with(b"ARROW1"), "{word:?}");
        assert_eq!(holds(&bytes, LZ4), lz4, "{word:?}");
        assert_eq!(holds(&bytes, ZSTD), zstd, "{word:?}");
        let table = read(bytes);
        assert_eq!(table.schema(), rows().schema(), "{word:?}");
        assert!(table.equals_missing(&rows()), "{word:?}");
    }
}

#[test]
fn record_batch_size_writes_record_batches_of_that_many_rows() {
    for (size, batches) in [(None, 1), (Some(0), 1), (Some(300), 4), (Some(1_000), 1)] {
        let given = size.map(|size| vec![("record_batch_size", Argument::Integer(size))]);
        let table = read(written(given.unwrap_or_default()));
        assert_eq!(table.first_col_n_chunks(), batches, "{size:?}");
        assert!(table.equals_missing(&rows()), "{size:?}");
    }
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
        let FileWriteFormat::Ipc(written) = &sink.file_format else {
            panic!("an IPC file: {:?}", sink.file_format);
        };
        (*written, sink.unified_sink_args.clone())
    };
    let (file, sink) = options(Vec::new());
    assert_eq!(
        file,
        IpcWriterOptions {
            compression: None,
            compat_level: CompatLevel::newest(),
            record_batch_size: None,
            record_batch_statistics: false,
        }
    );
    assert_eq!(sink, UnifiedSinkArgs::default());
    let (file, sink) = options(vec![
        ("compression", choice("zstd")),
        ("record_batch_size", Argument::Integer(0)),
        ("maintain_order", Argument::Boolean(Some(false))),
        ("mkdir", Argument::Boolean(Some(true))),
    ]);
    // Python's binding gives `zstd` at Polars' default level.
    assert_eq!(
        file.compression,
        Some(IpcCompression::ZSTD(ZstdLevel::default()))
    );
    assert_eq!(file.record_batch_size, Some(0));
    assert!(!sink.maintain_order && sink.mkdir, "{sink:?}");
    let (file, _) = options(vec![("compression", choice("lz4"))]);
    assert_eq!(file.compression, Some(IpcCompression::LZ4));
}

/// What Python refuses is refused at the build.
#[test]
fn an_argument_that_python_refuses_is_refused_at_the_build() {
    for (name, argument, names) in [
        (
            "record_batch_size",
            Argument::Integer(-1),
            "`record_batch_size` takes",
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

/// A call with no `path` is refused at the build, as Python's `sink_ipc` needs one.
#[test]
fn a_writer_without_a_path_is_refused_at_the_build() {
    let entry = dageist_catalog::entry("LazyFrame.sink_ipc").expect("the writer entry");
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
