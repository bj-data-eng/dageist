//! The value tests of `scan_ipc` and `scan_lines`: what each gives of a file, with each parameter
//! at its default and with each option, as Python's `pl.scan_ipc` and `pl.scan_lines` read the
//! file. Each expected value is derived by hand from what the file holds and from what Python's
//! documentation says of the option.

use std::fs::{self, File};
use std::path::PathBuf;

use polars::prelude::{DataFrame, DataType, Engine, IpcWriter, LazyFrame, SerWriter, df};
use polars_core::query_result::QueryResult;

use crate::catalog::{Argument, Arguments, Build, BuildError};

use super::build::builder_for;

/// A file of `bytes`, which is removed once it is opened: a reader reads the opened file.
fn opened(bytes: &[u8]) -> File {
    let path: PathBuf = std::env::temp_dir().join(format!(
        "dageist-ipc-lines-value-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::write(&path, bytes).expect("a new file");
    let file = File::open(&path).expect("the written file");
    fs::remove_file(&path).expect("the file is removed");
    file
}

/// The scan of a file of `bytes` by the reader entry `id` with `given` beside `source`, or why
/// the builder refuses it.
fn scanned(
    id: &str,
    bytes: &[u8],
    given: &[(&'static str, Argument)],
) -> Result<LazyFrame, BuildError> {
    let entry = dageist_catalog::entry(id).expect("the reader entry");
    let Build::Reader(build) = builder_for(entry) else {
        panic!("the builder of a reader entry reads a file");
    };
    let source = ("source", Argument::Path("not/read".to_owned()));
    let arguments = Arguments::for_entry(entry, std::iter::once(source).chain(given.to_vec()))
        .expect("arguments of the entry");
    build(opened(bytes), &arguments)
}

/// The rows of `frame`, which each of Polars' engines gives alike.
fn collected(frame: impl Fn() -> LazyFrame) -> DataFrame {
    let [in_memory, streaming] = [Engine::InMemory, Engine::Streaming].map(|engine| {
        match frame().collect_with_engine(engine).expect("the rows") {
            QueryResult::Single(read) => read,
            QueryResult::Multiple(_) => panic!("one table"),
        }
    });
    assert!(
        in_memory.equals_missing(&streaming),
        "{in_memory} {streaming}"
    );
    in_memory
}

fn rows_of(id: &str, bytes: &[u8], given: &[(&'static str, Argument)]) -> DataFrame {
    collected(|| scanned(id, bytes, given).expect("the scan"))
}

fn integers(table: &DataFrame, column: &str) -> Vec<Option<i64>> {
    let read = table.column(column).expect("the column");
    assert!(read.dtype().is_integer(), "{column} is no integer: {table}");
    read.cast(&DataType::Int64)
        .expect("integers")
        .i64()
        .expect("an Int64 column")
        .iter()
        .collect()
}

fn strings<'a>(table: &'a DataFrame, column: &str) -> Vec<Option<&'a str>> {
    table
        .column(column)
        .expect("the column")
        .str()
        .expect("a String column")
        .iter()
        .collect()
}

fn string(value: &str) -> Argument {
    Argument::String(value.to_owned())
}

fn integer(value: i64) -> Argument {
    Argument::Integer(value)
}

/// The bytes of an IPC file of four rows of an `Int64` column `n` and a `String` column `s`, in
/// two record batches of two rows.
fn four_rows() -> Vec<u8> {
    let mut written = df!(
        "n" => [Some(3_i64), None, Some(1), Some(2)],
        "s" => [Some("c"), Some("a"), None, Some("b")],
    )
    .expect("columns of four rows");
    let mut bytes = Vec::new();
    IpcWriter::new(&mut bytes)
        .with_record_batch_size(Some(2))
        .finish(&mut written)
        .expect("an IPC file");
    bytes
}

const IPC: &str = "polars.scan_ipc";
const LINES: &str = "polars.scan_lines";

#[test]
fn scan_ipc_gives_each_column_and_row_of_the_file_as_the_file_holds_them() {
    let read = rows_of(IPC, &four_rows(), &[]);
    // The order of the rows and the nulls are those of the file, across its two record batches,
    // and the columns those that the file names, with no row index and no column of a path or a
    // Hive partition.
    assert_eq!(read.get_column_names(), ["n", "s"]);
    assert_eq!(integers(&read, "n"), [Some(3), None, Some(1), Some(2)]);
    assert_eq!(strings(&read, "s"), [Some("c"), Some("a"), None, Some("b")]);
}

#[test]
fn scan_ipc_reads_n_rows_and_numbers_the_rows_from_the_offset() {
    let none = rows_of(IPC, &four_rows(), &[("n_rows", integer(0))]);
    assert_eq!(none.get_column_names(), ["n", "s"]);
    assert_eq!(none.height(), 0);
    let three = rows_of(IPC, &four_rows(), &[("n_rows", integer(3))]);
    assert_eq!(integers(&three, "n"), [Some(3), None, Some(1)]);

    // The row index is the first column, and counts from the offset over both record batches.
    let numbered = rows_of(IPC, &four_rows(), &[("row_index_name", string("i"))]);
    assert_eq!(numbered.get_column_names(), ["i", "n", "s"]);
    assert_eq!(
        integers(&numbered, "i"),
        [Some(0), Some(1), Some(2), Some(3)]
    );
    let from_five = rows_of(
        IPC,
        &four_rows(),
        &[
            ("row_index_name", string("i")),
            ("row_index_offset", integer(5)),
            ("n_rows", integer(2)),
        ],
    );
    assert_eq!(integers(&from_five, "i"), [Some(5), Some(6)]);
    assert_eq!(integers(&from_five, "n"), [Some(3), None]);

    // Without a name there is no row index, and Python does not convert the offset.
    let offset_alone = rows_of(IPC, &four_rows(), &[("row_index_offset", integer(-1))]);
    assert_eq!(offset_alone.get_column_names(), ["n", "s"]);
}

#[test]
fn scan_lines_gives_each_line_of_the_file_as_one_string() {
    // An empty line is a row, `\r\n` ends a line as `\n` does, a byte order mark stays in the
    // first line, and the line end of the last line adds no row.
    let read = rows_of(LINES, b"\xef\xbb\xbfa, b\r\n\n  \n\"c\n", &[]);
    assert_eq!(read.get_column_names(), ["line"]);
    assert_eq!(
        strings(&read, "line"),
        [Some("\u{feff}a, b"), Some(""), Some("  "), Some("\"c")]
    );
    // A last line with no line end is a line. A `\r` alone ends none, and the one at the end of
    // the file is no part of the last line.
    let unended = rows_of(LINES, b"a\rb\nc\r", &[]);
    assert_eq!(strings(&unended, "line"), [Some("a\rb"), Some("c")]);
    // No byte is no line, and the one `\n` is one empty line.
    assert_eq!(rows_of(LINES, b"", &[]).height(), 0);
    assert_eq!(strings(&rows_of(LINES, b"\n", &[]), "line"), [Some("")]);
}

#[test]
fn scan_lines_names_the_column_by_name_reads_n_rows_and_numbers_the_rows() {
    let lines = b"a\n\nb\nc\n";
    let named = rows_of(LINES, lines, &[("name", string("text"))]);
    assert_eq!(named.get_column_names(), ["text"]);
    assert_eq!(
        strings(&named, "text"),
        [Some("a"), Some(""), Some("b"), Some("c")]
    );
    let empty_name = rows_of(LINES, lines, &[("name", string(""))]);
    assert_eq!(empty_name.get_column_names(), [""]);

    let none = rows_of(LINES, lines, &[("n_rows", integer(0))]);
    assert_eq!(none.get_column_names(), ["line"]);
    assert_eq!(none.height(), 0);
    let two = rows_of(LINES, lines, &[("n_rows", integer(2))]);
    assert_eq!(strings(&two, "line"), [Some("a"), Some("")]);

    let numbered = rows_of(
        LINES,
        lines,
        &[
            ("row_index_name", string("i")),
            ("row_index_offset", integer(5)),
        ],
    );
    assert_eq!(numbered.get_column_names(), ["i", "line"]);
    assert_eq!(
        integers(&numbered, "i"),
        [Some(5), Some(6), Some(7), Some(8)]
    );
    let offset_alone = rows_of(LINES, lines, &[("row_index_offset", integer(-1))]);
    assert_eq!(offset_alone.get_column_names(), ["line"]);
}

#[test]
fn the_builders_refuse_a_count_or_an_offset_that_python_cannot_convert() {
    for id in [IPC, LINES] {
        for (given, parameter) in [
            (vec![("n_rows", integer(-1))], "n_rows"),
            (
                vec![
                    ("row_index_name", string("i")),
                    ("row_index_offset", integer(1 << 32)),
                ],
                "row_index_offset",
            ),
        ] {
            let refused = scanned(id, b"a\n", &given).map(drop).expect_err(parameter);
            assert!(
                refused.to_string().starts_with(&format!("`{parameter}`")),
                "{id}: {refused}"
            );
        }
    }
}

/// Polars pushes a slice from the end into the scan of lines. In the pinned release, a slice that
/// takes fewer rows than it counts back does not count some empty lines that it passes, so it can
/// give other lines, or none, with no error (#292). A move of `vendor/polars` to a release with the
/// correction changes the rows that this test expects of each such slice to those of the slice of
/// all the lines, which each comment gives.
#[test]
fn a_slice_of_lines_that_takes_fewer_rows_than_it_counts_back_misses_empty_lines_in_this_release() {
    let lines = b"a\n\nb\nc\n";
    let scan = || scanned(LINES, lines, &[]).expect("the scan");
    let all = collected(scan);
    assert_eq!(
        strings(&all, "line"),
        [Some("a"), Some(""), Some("b"), Some("c")]
    );
    // The third line from the end is the empty one: the right rows are `[""]`.
    let sliced = collected(|| scan().slice((-3_i64, 1_usize)));
    assert_eq!(strings(&sliced, "line"), [Some("a")]);
    // `tail` takes each line from the third from the end, and gives the right rows.
    let tail = collected(|| scan().tail(3));
    assert_eq!(strings(&tail, "line"), [Some(""), Some("b"), Some("c")]);

    // Several empty lines: the lines a, empty, b, empty, c, empty and d.
    let lines = b"a\n\nb\n\nc\n\nd\n";
    let scan = || scanned(LINES, lines, &[]).expect("the scan");
    // The fourth line from the end is the empty one before `c`, and the slice gives the line three
    // lines above it: the right rows are `[""]`.
    let sliced = collected(|| scan().slice((-4_i64, 1_usize)));
    assert_eq!(strings(&sliced, "line"), [Some("a")]);
    // The sixth line from the end is the empty one after `a`, and the slice gives no line: the
    // right rows are `[""]`.
    let sliced = collected(|| scan().slice((-6_i64, 1_usize)));
    assert_eq!(strings(&sliced, "line"), Vec::<Option<&str>>::new());
    let tail = collected(|| scan().tail(4));
    assert_eq!(
        strings(&tail, "line"),
        [Some(""), Some("c"), Some(""), Some("d")]
    );
}
