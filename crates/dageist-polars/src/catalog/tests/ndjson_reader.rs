//! The value tests of `scan_ndjson`: what it gives of a file of JSON lines, with each parameter at
//! its default and with each option, as Python's `pl.scan_ndjson` reads the file. Each expected
//! value is derived by hand from what the file holds and from what Python's documentation says of
//! the option.

use std::fs::{self, File};
use std::path::PathBuf;

use polars::prelude::{DataFrame, DataType, Engine, IntoLazy, LazyFrame, Schema, col, lit};
use polars_core::query_result::QueryResult;

use crate::catalog::{Argument, Arguments, Build, BuildError};

use super::build::builder_for;

/// A file of `bytes`, which is removed once it is opened: a reader reads the opened file.
fn opened(bytes: &[u8]) -> File {
    let path: PathBuf = std::env::temp_dir().join(format!(
        "dageist-ndjson-value-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::write(&path, bytes).expect("a new file");
    let file = File::open(&path).expect("the written file");
    fs::remove_file(&path).expect("the file is removed");
    file
}

/// The scan of a file of `bytes` with `given` beside `source`, or why the builder refuses it.
fn scanned(bytes: &[u8], given: &[(&'static str, Argument)]) -> Result<LazyFrame, BuildError> {
    let entry = dageist_catalog::entry("polars.scan_ndjson").expect("the reader entry");
    let Build::Reader(build) = builder_for(entry) else {
        panic!("the builder of a reader entry reads a file");
    };
    let source = ("source", Argument::Path("not/read".to_owned()));
    let arguments = Arguments::for_entry(entry, std::iter::once(source).chain(given.to_vec()))
        .expect("arguments of the entry");
    build(opened(bytes), &arguments)
}

/// The rows of `frame`, which each of Polars' engines gives alike, or why neither gives them.
fn try_collected(frame: impl Fn() -> LazyFrame) -> Result<DataFrame, String> {
    let [in_memory, streaming] = [Engine::InMemory, Engine::Streaming].map(|engine| {
        frame()
            .collect_with_engine(engine)
            .map(|result| match result {
                QueryResult::Single(read) => read,
                QueryResult::Multiple(_) => panic!("one table"),
            })
            .map_err(|error| error.to_string())
    });
    match (in_memory, streaming) {
        (Ok(in_memory), Ok(streaming)) => {
            assert!(
                in_memory.equals_missing(&streaming),
                "{in_memory} {streaming}"
            );
            Ok(in_memory)
        }
        (Err(error), Err(_)) => Err(error),
        (in_memory, streaming) => panic!("{in_memory:?} {streaming:?}"),
    }
}

fn collected(frame: impl Fn() -> LazyFrame) -> DataFrame {
    try_collected(frame).expect("the rows")
}

fn rows_of(bytes: &[u8], given: &[(&'static str, Argument)]) -> DataFrame {
    collected(|| scanned(bytes, given).expect("the scan"))
}

/// Why the schema or the rows of a file of `bytes` with `given` cannot be read.
fn refusal_of(bytes: &[u8], given: &[(&'static str, Argument)]) -> String {
    let mut frame = match scanned(bytes, given) {
        Ok(frame) => frame,
        Err(error) => return error.to_string(),
    };
    if let Err(error) = frame.collect_schema() {
        return error.to_string();
    }
    try_collected(|| scanned(bytes, given).expect("the scan")).expect_err("refused rows")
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

fn dtypes(table: &DataFrame) -> Vec<DataType> {
    table.dtypes()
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

fn columns(columns: &[(&str, DataType)]) -> Argument {
    let mut schema = Schema::default();
    for (name, dtype) in columns {
        schema.insert((*name).into(), dtype.clone());
    }
    Argument::Pairs(
        schema
            .into_iter()
            .map(|(name, dtype)| {
                (
                    Argument::Columns(vec![name.to_string()]),
                    Argument::Dtype(dtype),
                )
            })
            .collect(),
    )
}

/// Three rows of `n` and `s`, with an empty line among them and one at the end.
const ROWS: &[u8] = b"{\"n\":1,\"s\":\"a\"}\n\n{\"n\":2,\"s\":\"b\"}\n{\"n\":null,\"s\":\"c\"}\n\n";

#[test]
fn scan_ndjson_gives_a_column_for_each_key_and_a_row_for_each_line_that_is_not_blank() {
    let read = rows_of(ROWS, &[]);
    // The columns are the keys of the lines, in their order, with no row index and no column of a
    // path. Polars infers an integer as `Int64` and a string as `String`.
    assert_eq!(read.get_column_names(), ["n", "s"]);
    assert_eq!(dtypes(&read), [DataType::Int64, DataType::String]);
    assert_eq!(integers(&read, "n"), [Some(1), Some(2), None]);
    assert_eq!(strings(&read, "s"), [Some("a"), Some("b"), Some("c")]);
    // A line of each dtype of JSON, a date in a string among them, which stays a string.
    let read = rows_of(
        b"{\"b\":true,\"f\":1.5,\"d\":\"2024-03-05\",\"l\":[1,2],\"e\":null}\n",
        &[],
    );
    assert_eq!(
        dtypes(&read),
        [
            DataType::Boolean,
            DataType::Float64,
            DataType::String,
            DataType::List(Box::new(DataType::Int64)),
            DataType::Null,
        ]
    );
    // A line without a key gives null there, and of a key that a line holds twice, Polars reads
    // the first value.
    let read = rows_of(b"{\"n\":1,\"n\":2}\n{\"s\":\"x\"}\n", &[]);
    assert_eq!(integers(&read, "n"), [Some(1), None]);
    assert_eq!(strings(&read, "s"), [None, Some("x")]);
}

#[test]
fn scan_ndjson_reads_n_rows_and_numbers_the_rows_from_the_offset() {
    let none = rows_of(ROWS, &[("n_rows", integer(0))]);
    assert_eq!(none.get_column_names(), ["n", "s"]);
    assert_eq!(none.height(), 0);
    let two = rows_of(ROWS, &[("n_rows", integer(2))]);
    assert_eq!(integers(&two, "n"), [Some(1), Some(2)]);

    let numbered = rows_of(ROWS, &[("row_index_name", string("i"))]);
    assert_eq!(numbered.get_column_names(), ["i", "n", "s"]);
    assert_eq!(integers(&numbered, "i"), [Some(0), Some(1), Some(2)]);
    let from_five = rows_of(
        ROWS,
        &[
            ("row_index_name", string("i")),
            ("row_index_offset", integer(5)),
        ],
    );
    assert_eq!(integers(&from_five, "i"), [Some(5), Some(6), Some(7)]);
    // Without a name there is no row index, and Python does not convert the offset.
    let offset_alone = rows_of(ROWS, &[("row_index_offset", integer(-1))]);
    assert_eq!(offset_alone.get_column_names(), ["n", "s"]);
}

#[test]
fn schema_gives_the_columns_and_their_dtypes_and_drops_each_other_key() {
    // The columns of `schema` are taken by name, in its order; a key that it lacks is not read,
    // and a column that no line holds is null.
    let read = rows_of(
        ROWS,
        &[(
            "schema",
            columns(&[("y", DataType::Int64), ("n", DataType::Float64)]),
        )],
    );
    assert_eq!(read.get_column_names(), ["y", "n"]);
    assert_eq!(dtypes(&read), [DataType::Int64, DataType::Float64]);
    assert_eq!(read.column("y").expect("y").null_count(), 3);
    assert_eq!(
        read.column("n")
            .expect("n")
            .f64()
            .expect("floats")
            .iter()
            .collect::<Vec<_>>(),
        [Some(1.0), Some(2.0), None]
    );
    // A `schema` of no column gives no column and every row.
    let read = rows_of(ROWS, &[("schema", columns(&[]))]);
    assert_eq!((read.height(), read.width()), (3, 0));
    let counted = collected(|| {
        scanned(ROWS, &[("schema", columns(&[]))])
            .expect("the scan")
            .select([polars::prelude::len()])
    });
    assert_eq!(integers(&counted, "len"), [Some(3)]);
    // Polars reads no line for it, so that a line that is no valid JSON is a row too.
    let read = rows_of(b"{\"n\":1}\n\nabc\n", &[("schema", columns(&[]))]);
    assert_eq!((read.height(), read.width()), (2, 0));
}

#[test]
fn schema_overrides_gives_the_named_columns_their_dtype_and_infers_the_others() {
    let read = rows_of(
        ROWS,
        &[("schema_overrides", columns(&[("n", DataType::String)]))],
    );
    assert_eq!(read.get_column_names(), ["n", "s"]);
    assert_eq!(strings(&read, "n"), [Some("1"), Some("2"), None]);
    assert_eq!(strings(&read, "s"), [Some("a"), Some("b"), Some("c")]);
    // A name that no inferred column has is refused.
    let refused = refusal_of(
        ROWS,
        &[("schema_overrides", columns(&[("zz", DataType::String)]))],
    );
    assert!(refused.contains("zz"), "{refused}");
}

/// A column `n` of the integer 1 in each of 100 lines, and then a line of `n` of a float and a
/// key `x`.
fn after_a_hundred_lines() -> Vec<u8> {
    let mut bytes = Vec::new();
    for _ in 0..100 {
        bytes.extend_from_slice(b"{\"n\":1}\n");
    }
    bytes.extend_from_slice(b"{\"n\":1.5,\"x\":2}\n");
    bytes
}

#[test]
fn infer_schema_length_says_which_lines_give_the_columns_and_their_dtypes() {
    // The default reads 100 lines, so the float of the 101st is refused.
    let refused = refusal_of(&after_a_hundred_lines(), &[]);
    assert!(refused.contains("1.5"), "{refused}");
    for length in [integer(101), Argument::PythonNone] {
        let read = rows_of(&after_a_hundred_lines(), &[("infer_schema_length", length)]);
        assert_eq!(read.get_column_names(), ["n", "x"]);
        assert_eq!(dtypes(&read), [DataType::Float64, DataType::Int64]);
    }
    // A key that the first line past the inferred lines holds is dropped with no error in the
    // pinned release (#292).
    let read = rows_of(
        b"{\"n\":1}\n{\"n\":2,\"x\":3}\n",
        &[("infer_schema_length", integer(1))],
    );
    assert_eq!(read.get_column_names(), ["n"]);
    assert_eq!(integers(&read, "n"), [Some(1), Some(2)]);
    let read = rows_of(
        b"{\"n\":1}\n{\"n\":2,\"x\":3}\n",
        &[("infer_schema_length", integer(2))],
    );
    assert_eq!(read.get_column_names(), ["n", "x"]);
}

#[test]
fn ignore_errors_gives_null_for_a_value_that_does_not_parse_and_past_inference_for_another_json_value()
 {
    let bytes = b"{\"n\":1}\n{\"n\":true}\n[1]\n{\"n\":2}\n";
    let given = [("infer_schema_length", integer(1))];
    let refused = refusal_of(bytes, &given);
    assert!(refused.contains("true"), "{refused}");
    let read = rows_of(
        bytes,
        &[
            ("infer_schema_length", integer(1)),
            ("ignore_errors", boolean(true)),
        ],
    );
    assert_eq!(integers(&read, "n"), [Some(1), None, None, Some(2)]);
    assert_eq!(
        integers(&rows_of(ROWS, &[("ignore_errors", boolean(false))]), "n"),
        [Some(1), Some(2), None]
    );
    // A line that is no valid JSON is refused with `ignore_errors` too.
    let refused = refusal_of(
        b"{\"n\":1}\nabc\n",
        &[
            ("infer_schema_length", integer(1)),
            ("ignore_errors", boolean(true)),
        ],
    );
    assert!(refused.contains("error parsing line"), "{refused}");
    // Polars infers the columns the same way with `ignore_errors`, so that a list among the lines
    // that infer them, which the default length holds, fails the scan.
    let refused = refusal_of(
        b"{\"n\":1}\n[1]\n{\"n\":2}\n",
        &[("ignore_errors", boolean(true))],
    );
    assert!(
        refused.contains("failed to determine supertype"),
        "{refused}"
    );
}

#[test]
fn the_builder_refuses_what_python_refuses_when_it_builds_the_scan() {
    for (given, message) in [
        (
            vec![("infer_schema_length", integer(0))],
            "'infer_schema_length' should be positive",
        ),
        (
            vec![
                ("schema", columns(&[("n", DataType::Int64)])),
                ("infer_schema_length", integer(0)),
            ],
            "'infer_schema_length' should be positive",
        ),
        (
            vec![("infer_schema_length", integer(-1))],
            "`infer_schema_length`",
        ),
        (vec![("n_rows", integer(-1))], "`n_rows`"),
        (
            vec![
                ("row_index_name", string("i")),
                ("row_index_offset", integer(1 << 32)),
            ],
            "`row_index_offset`",
        ),
        (
            vec![("ignore_errors", Argument::Boolean(None))],
            "`ignore_errors`",
        ),
    ] {
        let refused = scanned(ROWS, &given).map(drop).expect_err(message);
        assert!(refused.to_string().contains(message), "{refused}");
    }
}

/// Polars pushes a slice into the scan of JSON lines. In the pinned release, a slice whose offset
/// skips past a blank line can give other rows, with no error (#292). A move of `vendor/polars`
/// to a release with the correction changes the rows that this test expects of each such slice to
/// those of the slice of all the rows, which each comment gives.
#[test]
fn a_slice_of_json_lines_that_skips_past_a_blank_line_gives_other_rows_in_this_release() {
    // A blank line before the rows 1, 2 and 3.
    let lines = b"\n{\"n\":1}\n{\"n\":2}\n{\"n\":3}\n";
    let scan = || scanned(lines, &[]).expect("the scan");
    assert_eq!(integers(&collected(scan), "n"), [Some(1), Some(2), Some(3)]);
    // The second row is 2: the right rows are `[2]`.
    let sliced = collected(|| scan().slice((1_i64, 1_usize)));
    assert_eq!(integers(&sliced, "n"), [Some(1)]);
    // Past the last row there is none: the right rows are `[]`.
    let sliced = collected(|| scan().slice((3_i64, 1_usize)));
    assert_eq!(integers(&sliced, "n"), [Some(3)]);
    // The row index beside the slice is that of the right row: the right rows are `[(1, 2)]`.
    let sliced = collected(|| scan().with_row_index("i", None).slice((1_i64, 1_usize)));
    assert_eq!(integers(&sliced, "i"), [Some(1)]);
    assert_eq!(integers(&sliced, "n"), [Some(1)]);
    // A slice at the offset 0 and `head` give the right rows.
    assert_eq!(
        integers(&collected(|| scan().slice((0_i64, 2_usize))), "n"),
        [Some(1), Some(2)]
    );
    assert_eq!(
        integers(&collected(|| scan().limit(2)), "n"),
        [Some(1), Some(2)]
    );
    // A filter before the slice keeps Polars from pushing the slice into the scan, which gives the
    // right rows.
    let filtered = collected(|| scan().filter(col("n").gt(lit(0))).slice((1_i64, 1_usize)));
    assert_eq!(integers(&filtered, "n"), [Some(2)]);

    // Two blank lines after the rows 1, 2 and 3. The third row from the end is 1: the right rows
    // are `[1]`.
    let lines = b"{\"n\":1}\n{\"n\":2}\n{\"n\":3}\n\n\n";
    let scan = || scanned(lines, &[]).expect("the scan");
    let sliced = collected(|| scan().slice((-3_i64, 1_usize)));
    assert_eq!(integers(&sliced, "n"), [Some(2)]);
    // `tail` takes each row from the third from the end, and gives the right rows.
    assert_eq!(
        integers(&collected(|| scan().tail(3)), "n"),
        [Some(1), Some(2), Some(3)]
    );
    // The rows of a `DataFrame` of the file have no such fault.
    let all = collected(scan);
    let sliced = collected(|| all.clone().lazy().slice((-3_i64, 1_usize)));
    assert_eq!(integers(&sliced, "n"), [Some(1)]);
}
