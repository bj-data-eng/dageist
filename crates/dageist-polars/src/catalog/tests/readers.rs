//! The value tests of the reader entries: what each gives of a file, with each parameter at its
//! default and with each option, as Python's `pl.scan_parquet` reads the file. The expected rows
//! are derived by hand from the rows that the test writes and from what Python's documentation
//! says of each option.

use std::fs::{self, File};
use std::path::PathBuf;

use polars::prelude::{DataFrame, DataType, Engine, ParquetWriter, df};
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

/// The columns `n` and `s` of the file of the tests of the options, four rows.
fn four_rows() -> DataFrame {
    df!(
        "n" => [Some(3_i64), None, Some(1), Some(2)],
        "s" => [Some("c"), Some("a"), None, Some("b")],
    )
    .expect("columns of four rows")
}

/// Builds the scan of a file of [`four_rows`] with `given` beside `source`, and collects it in
/// each of Polars' engines. Each engine gives the same table or the same refusal.
fn read_with(given: Vec<(&'static str, Argument)>) -> Result<DataFrame, String> {
    let entry = dageist_catalog::entry("polars.scan_parquet").expect("the reader entry");
    let Build::Reader(build) = builder_for(entry) else {
        panic!("the builder of a reader entry reads a file");
    };
    let source = ("source", Argument::Path("not/read.parquet".to_owned()));
    let arguments = Arguments::for_entry(entry, std::iter::once(source).chain(given))
        .expect("arguments of the entry");
    let [in_memory, streaming] = [Engine::InMemory, Engine::Streaming].map(|engine| {
        let frame = build(opened(&mut four_rows()), &arguments).map_err(|error| error.to_string());
        frame.and_then(|frame| match frame.collect_with_engine(engine) {
            Ok(QueryResult::Single(read)) => Ok(read),
            Ok(QueryResult::Multiple(_)) => panic!("one table"),
            Err(error) => Err(error.to_string()),
        })
    });
    match (&in_memory, &streaming) {
        (Ok(first), Ok(second)) => assert!(first.equals_missing(second), "{first} {second}"),
        (Err(_), Err(_)) => {}
        _ => panic!("the engines differ: {in_memory:?} {streaming:?}"),
    }
    in_memory
}

fn integers(table: &DataFrame, column: &str) -> Vec<Option<i64>> {
    table
        .column(column)
        .expect("the column")
        .cast(&DataType::Int64)
        .expect("integers")
        .i64()
        .expect("an Int64 column")
        .iter()
        .collect()
}

fn schema_of(columns: &[(&str, DataType)]) -> Argument {
    Argument::Pairs(
        columns
            .iter()
            .map(|(name, dtype)| {
                (
                    Argument::Columns(vec![(*name).to_owned()]),
                    Argument::Dtype(dtype.clone()),
                )
            })
            .collect(),
    )
}

fn choice(word: &str) -> Argument {
    Argument::Choice(word.to_owned())
}

#[test]
fn n_rows_gives_the_first_rows_of_the_file() {
    let read =
        |n_rows| read_with(vec![("n_rows", Argument::Integer(n_rows))]).expect("the first rows");
    assert_eq!(integers(&read(0), "n"), []);
    // The first two of the four rows: 3 and a null.
    assert_eq!(integers(&read(2), "n"), [Some(3), None]);
    // As many rows as the file has, at the edges of `UInt32` too.
    for n_rows in [4, i64::from(u32::MAX), 1 << 32, i64::MAX] {
        assert_eq!(
            integers(&read(n_rows), "n"),
            [Some(3), None, Some(1), Some(2)]
        );
    }
}

#[test]
fn row_index_name_inserts_a_first_column_that_counts_from_row_index_offset() {
    let name = ("row_index_name", Argument::String("i".to_owned()));
    let read = read_with(vec![name.clone()]).expect("an index from 0");
    assert_eq!(read.get_column_names(), ["i", "n", "s"]);
    assert_eq!(read.column("i").expect("i").dtype(), &DataType::UInt32);
    assert_eq!(integers(&read, "i"), [Some(0), Some(1), Some(2), Some(3)]);
    let read = read_with(vec![
        name.clone(),
        ("row_index_offset", Argument::Integer(5)),
    ])
    .expect("an index from 5");
    assert_eq!(integers(&read, "i"), [Some(5), Some(6), Some(7), Some(8)]);
    // The rows of `n_rows` are counted from the offset too.
    let read = read_with(vec![
        name,
        ("row_index_offset", Argument::Integer(5)),
        ("n_rows", Argument::Integer(2)),
    ])
    .expect("an index of two rows");
    assert_eq!(integers(&read, "i"), [Some(5), Some(6)]);
}

#[test]
fn row_index_offset_without_a_name_is_not_read() {
    for offset in [5, -1, 1 << 32] {
        let read =
            read_with(vec![("row_index_offset", Argument::Integer(offset))]).expect("no row index");
        assert_eq!(read.get_column_names(), ["n", "s"], "{offset}");
        assert_eq!(read.height(), 4);
    }
}

#[test]
fn schema_gives_the_columns_in_its_order() {
    let schema = schema_of(&[("s", DataType::String), ("n", DataType::Int64)]);
    let read = read_with(vec![("schema", schema)]).expect("columns by name");
    assert_eq!(read.get_column_names(), ["s", "n"]);
    assert_eq!(integers(&read, "n"), [Some(3), None, Some(1), Some(2)]);
    // A dtype that is not the file's fails when the rows are read.
    let wrong = schema_of(&[("n", DataType::String), ("s", DataType::String)]);
    let refused = read_with(vec![("schema", wrong)]).expect_err("another dtype");
    assert!(refused.contains("data type mismatch"), "{refused}");
    // A key given twice keeps its first position and its last dtype, as a Python `dict` does.
    let twice = schema_of(&[
        ("n", DataType::String),
        ("s", DataType::String),
        ("n", DataType::Int64),
    ]);
    let read = read_with(vec![("schema", twice)]).expect("the last dtype");
    assert_eq!(read.get_column_names(), ["n", "s"]);
}

#[test]
fn missing_columns_inserts_a_column_of_schema_that_the_file_lacks_or_refuses_it() {
    let schema = || {
        (
            "schema",
            schema_of(&[
                ("n", DataType::Int64),
                ("s", DataType::String),
                ("y", DataType::Int64),
            ]),
        )
    };
    let read = read_with(vec![schema(), ("missing_columns", choice("insert"))])
        .expect("a column of nulls");
    assert_eq!(read.get_column_names(), ["n", "s", "y"]);
    assert_eq!(integers(&read, "y"), [None, None, None, None]);
    for given in [
        vec![schema()],
        vec![schema(), ("missing_columns", choice("raise"))],
    ] {
        read_with(given).expect_err("a missing column");
    }
}

#[test]
fn extra_columns_leaves_out_a_column_of_the_file_that_schema_lacks_or_refuses_it() {
    let schema = || ("schema", schema_of(&[("n", DataType::Int64)]));
    let read = read_with(vec![schema(), ("extra_columns", choice("ignore"))])
        .expect("the column of the schema");
    assert_eq!(read.get_column_names(), ["n"]);
    assert_eq!(integers(&read, "n"), [Some(3), None, Some(1), Some(2)]);
    for given in [
        vec![schema()],
        vec![schema(), ("extra_columns", choice("raise"))],
    ] {
        let refused = read_with(given).expect_err("an extra column");
        assert!(refused.contains("extra column"), "{refused}");
    }
}

#[test]
fn an_integer_that_python_cannot_convert_is_refused_at_the_build() {
    let name = ("row_index_name", Argument::String("i".to_owned()));
    for given in [
        vec![("n_rows", Argument::Integer(-1))],
        vec![name.clone(), ("row_index_offset", Argument::Integer(-1))],
        vec![name, ("row_index_offset", Argument::Integer(1 << 32))],
    ] {
        let refused = read_with(given).expect_err("out of range");
        assert!(refused.contains("<= n <="), "{refused}");
    }
}
