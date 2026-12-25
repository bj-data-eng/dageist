//! The value tests of the reader entries: what each gives of a file, with each parameter at its
//! default, as Python's `pl.scan_parquet` reads the file. The expected rows are the rows that the
//! test writes, derived by hand.

use std::fs::{self, File};
use std::path::PathBuf;

use polars::prelude::{DataFrame, Engine, ParquetWriter, df};
use polars_core::query_result::QueryResult;

use crate::catalog::{Argument, Arguments, Build};

use super::build::builder_for;

/// A file of its own, which is removed once it is opened: a reader reads the opened file.
fn opened(table: &mut DataFrame) -> File {
    let path: PathBuf = std::env::temp_dir().join(format!(
        "dageist-reader-value-{}-{:?}.parquet",
        std::process::id(),
        std::thread::current().id()
    ));
    ParquetWriter::new(File::create(&path).expect("a new file"))
        .finish(table)
        .expect("a Parquet file");
    let file = File::open(&path).expect("the written file");
    fs::remove_file(&path).expect("the file is removed");
    file
}

#[test]
fn scan_parquet_gives_each_column_and_row_of_the_file_as_the_file_holds_them() {
    let entry = dageist_catalog::entry("polars.scan_parquet").expect("the reader entry");
    let Build::Reader(build) = builder_for(entry) else {
        panic!("the builder of a reader entry reads a file");
    };
    // The builder reads the opened file, whatever its arguments' path says.
    let arguments = Arguments::for_entry(
        entry,
        [("source", Argument::Path("not/read.parquet".to_owned()))],
    )
    .expect("the path of a source");
    let mut written = df!(
        "n" => [Some(3_i64), None, Some(1), Some(2)],
        "s" => [Some("c"), Some("a"), None, Some("b")],
    )
    .expect("columns of four rows");
    for engine in [Engine::InMemory, Engine::Streaming] {
        let read = build(opened(&mut written), &arguments)
            .expect("the scan")
            .collect_with_engine(engine)
            .expect("the rows");
        let QueryResult::Single(read) = read else {
            panic!("one table");
        };
        // The order of the rows and the nulls are those of the file, and the columns those that
        // the file names, with no row index and no column of a path or a Hive partition.
        assert_eq!(read.get_column_names(), ["n", "s"], "{engine:?}");
        let n: Vec<Option<i64>> = read
            .column("n")
            .expect("n")
            .i64()
            .expect("an Int64 column")
            .iter()
            .collect();
        assert_eq!(n, [Some(3), None, Some(1), Some(2)], "{engine:?}");
        let s: Vec<Option<&str>> = read
            .column("s")
            .expect("s")
            .str()
            .expect("a String column")
            .iter()
            .collect();
        assert_eq!(s, [Some("c"), Some("a"), None, Some("b")], "{engine:?}");
    }
}
