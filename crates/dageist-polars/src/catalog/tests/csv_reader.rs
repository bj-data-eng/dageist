//! The value tests of `scan_csv`: what each gives of a file, with each parameter at its default and
//! with each option, as Python's `pl.scan_csv` reads the file. Each expected value is derived by
//! hand from the bytes of the file and from what Python's documentation says of the option.

use std::fs::{self, File};
use std::path::PathBuf;

use polars::prelude::{DataFrame, DataType, Engine};
use polars_core::query_result::QueryResult;

use crate::catalog::{Argument, Arguments, Build};

use super::build::builder_for;

/// A file of `bytes`, which is removed once it is opened: a reader reads the opened file.
fn opened(bytes: &[u8]) -> File {
    let path: PathBuf = std::env::temp_dir().join(format!(
        "dageist-csv-value-{}-{:?}.csv",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::write(&path, bytes).expect("a new file");
    let file = File::open(&path).expect("the written file");
    fs::remove_file(&path).expect("the file is removed");
    file
}

/// Builds the scan of a file of `bytes` with `given` beside `source`, and collects it in each of
/// Polars' engines. Each engine gives the same table or the same refusal.
fn read(bytes: &[u8], given: Vec<(&'static str, Argument)>) -> Result<DataFrame, String> {
    let entry = dageist_catalog::entry("polars.scan_csv").expect("the reader entry");
    let Build::Reader(build) = builder_for(entry) else {
        panic!("the builder of a reader entry reads a file");
    };
    let source = ("source", Argument::Path("not/read.csv".to_owned()));
    let arguments = Arguments::for_entry(entry, std::iter::once(source).chain(given))
        .expect("arguments of the entry");
    let [in_memory, streaming] = [Engine::InMemory, Engine::Streaming].map(|engine| {
        let frame = build(opened(bytes), &arguments).map_err(|error| error.to_string());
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

fn rows_of(bytes: &[u8], given: Vec<(&'static str, Argument)>) -> DataFrame {
    read(bytes, given).expect("the rows of the file")
}

fn refusal_of(bytes: &[u8], given: Vec<(&'static str, Argument)>) -> String {
    read(bytes, given).expect_err("the file is refused")
}

/// The values of a column of integers. The cast alone would give a null for a `String` that is no
/// integer, so the dtype is asserted first.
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

fn strings(table: &DataFrame, column: &str) -> Vec<Option<String>> {
    table
        .column(column)
        .expect("the column")
        .str()
        .expect("a String column")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn some<const N: usize>(values: [&str; N]) -> Vec<Option<String>> {
    values.map(|value| Some(value.to_owned())).to_vec()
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

fn word(value: &str) -> Argument {
    Argument::Choice(value.to_owned())
}

/// The pairs of a column and a dtype, as `schema` and `schema_overrides` take them.
fn columns(columns: &[(&str, DataType)]) -> Argument {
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

fn list(values: &[&str]) -> Argument {
    Argument::Many(values.iter().map(|value| string(value)).collect())
}

fn floats(table: &DataFrame, column: &str) -> Vec<Option<f64>> {
    table
        .column(column)
        .expect("the column")
        .f64()
        .expect("a Float64 column")
        .iter()
        .collect()
}

fn dtypes(table: &DataFrame) -> Vec<DataType> {
    table
        .columns()
        .iter()
        .map(|column| column.dtype().clone())
        .collect()
}

/// Three rows of an integer column `n` and a string column `s`.
const ROWS: &[u8] = b"n,s\n1,a\n2,b\n3,c\n";

#[test]
fn scan_csv_names_the_columns_by_the_first_line_and_infers_their_dtypes() {
    let read = rows_of(ROWS, Vec::new());
    assert_eq!(read.get_column_names(), ["n", "s"]);
    assert_eq!(read.column("n").expect("n").dtype(), &DataType::Int64);
    assert_eq!(integers(&read, "n"), [Some(1), Some(2), Some(3)]);
    assert_eq!(strings(&read, "s"), some(["a", "b", "c"]));
    // With `has_header=False` the first line is a row, and both columns are strings.
    let read = rows_of(ROWS, vec![("has_header", boolean(false))]);
    assert_eq!(read.width(), 2);
    assert_eq!(read.height(), 4);
    let first = read.columns()[0].clone();
    assert_eq!(first.dtype(), &DataType::String);
    assert_eq!(
        first.str().expect("a String column").get(0),
        Some("n"),
        "the first line"
    );
}

#[test]
fn separator_is_the_byte_between_the_fields() {
    let bytes = b"n;s\n1;a,b\n";
    let read = rows_of(bytes, vec![("separator", string(";"))]);
    assert_eq!(read.get_column_names(), ["n", "s"]);
    assert_eq!(integers(&read, "n"), [Some(1)]);
    assert_eq!(strings(&read, "s"), some(["a,b"]));
    // By the default `,`, the header is one column `n;s`.
    let read = refusal_of(bytes, Vec::new());
    assert!(read.contains("found more fields"), "{read}");
    // A separator that is the end of a line reads each line as one column.
    let read = rows_of(ROWS, vec![("separator", string("\n"))]);
    assert_eq!(read.get_column_names(), ["n,s"]);
    assert_eq!(strings(&read, "n,s"), some(["1,a", "2,b", "3,c"]));
}

#[test]
fn quote_char_quotes_a_field_and_an_empty_one_turns_quoting_off() {
    let bytes = b"s,n\n'x,y',2\n";
    let read = rows_of(bytes, vec![("quote_char", string("'"))]);
    assert_eq!(strings(&read, "s"), some(["x,y"]));
    assert_eq!(integers(&read, "n"), [Some(2)]);
    // By the default `"`, `'x` and `y'` are two fields, one more than the header names.
    let refused = refusal_of(bytes, Vec::new());
    assert!(refused.contains("found more fields"), "{refused}");
    let quoted = b"s\n\"x\"\n";
    assert_eq!(strings(&rows_of(quoted, Vec::new()), "s"), some(["x"]));
    assert_eq!(
        strings(&rows_of(quoted, vec![("quote_char", string(""))]), "s"),
        some(["\"x\""])
    );
}

#[test]
fn eol_char_is_the_byte_that_ends_a_line() {
    let bytes = b"n,s;1,a;2,b;";
    let read = rows_of(bytes, vec![("eol_char", string(";"))]);
    assert_eq!(integers(&read, "n"), [Some(1), Some(2)]);
    assert_eq!(strings(&read, "s"), some(["a", "b"]));
    // The binding takes the first byte of a longer `eol_char`.
    let read = rows_of(bytes, vec![("eol_char", string(";x"))]);
    assert_eq!(integers(&read, "n"), [Some(1), Some(2)]);
}

#[test]
fn comment_prefix_skips_the_lines_that_begin_with_it() {
    let bytes = b"#c\nn\n//d\n1\n# e\n2\n";
    let read = rows_of(bytes, vec![("comment_prefix", string("#"))]);
    // `//d` is a row of the column, so its dtype is `String`.
    assert_eq!(strings(&read, "n"), some(["//d", "1", "2"]));
    let read = rows_of(b"//c\nn\n//d\n1\n", vec![("comment_prefix", string("//"))]);
    assert_eq!(integers(&read, "n"), [Some(1)]);
}

#[test]
fn skip_rows_counts_no_comment_line_and_skip_lines_counts_each_line() {
    let bytes = b"#c\nx\nn\n1\n";
    let comment = ("comment_prefix", string("#"));
    // One row is `x`, so the header is `n`.
    let read = rows_of(bytes, vec![comment.clone(), ("skip_rows", integer(1))]);
    assert_eq!(read.get_column_names(), ["n"]);
    assert_eq!(integers(&read, "n"), [Some(1)]);
    // One line is `#c`, so the header is `x`.
    let read = rows_of(bytes, vec![comment, ("skip_lines", integer(1))]);
    assert_eq!(read.get_column_names(), ["x"]);
    assert_eq!(strings(&read, "x"), some(["n", "1"]));
    // Past the file, there is no header.
    let refused = refusal_of(ROWS, vec![("skip_rows", integer(9))]);
    assert!(refused.contains("empty CSV"), "{refused}");
}

#[test]
fn skip_rows_after_header_skips_the_first_rows_of_the_table() {
    let read = rows_of(ROWS, vec![("skip_rows_after_header", integer(1))]);
    assert_eq!(read.get_column_names(), ["n", "s"]);
    assert_eq!(integers(&read, "n"), [Some(2), Some(3)]);
}

#[test]
fn n_rows_gives_the_first_rows_of_the_file() {
    let read = |n_rows| rows_of(ROWS, vec![("n_rows", integer(n_rows))]);
    assert_eq!(read(0).height(), 0);
    assert_eq!(integers(&read(2), "n"), [Some(1), Some(2)]);
    assert_eq!(integers(&read(i64::MAX), "n"), [Some(1), Some(2), Some(3)]);
}

#[test]
fn row_index_name_inserts_a_first_column_that_counts_from_row_index_offset() {
    let name = ("row_index_name", string("i"));
    let read = rows_of(ROWS, vec![name.clone()]);
    assert_eq!(read.get_column_names(), ["i", "n", "s"]);
    assert_eq!(read.column("i").expect("i").dtype(), &DataType::UInt32);
    assert_eq!(integers(&read, "i"), [Some(0), Some(1), Some(2)]);
    let read = rows_of(ROWS, vec![name, ("row_index_offset", integer(5))]);
    assert_eq!(integers(&read, "i"), [Some(5), Some(6), Some(7)]);
    // Without a name there is no row index, and the offset is not read.
    let read = rows_of(ROWS, vec![("row_index_offset", integer(-1))]);
    assert_eq!(read.get_column_names(), ["n", "s"]);
}

#[test]
fn encoding_refuses_or_replaces_bytes_that_are_not_utf_8() {
    let bytes = b"s\n\xff\n";
    for given in [
        Vec::new(),
        vec![("encoding", Argument::Choice("utf8".into()))],
    ] {
        let refused = refusal_of(bytes, given);
        assert!(refused.contains("utf-8"), "{refused}");
    }
    let lossy = vec![("encoding", Argument::Choice("utf8-lossy".into()))];
    assert_eq!(strings(&rows_of(bytes, lossy), "s"), some(["\u{fffd}"]));
}

#[test]
fn truncate_ragged_lines_drops_the_fields_past_the_header() {
    let bytes = b"n,s\n1,a,x\n";
    let read = rows_of(bytes, vec![("truncate_ragged_lines", boolean(true))]);
    assert_eq!(read.get_column_names(), ["n", "s"]);
    assert_eq!(strings(&read, "s"), some(["a"]));
    for given in [
        Vec::new(),
        vec![("truncate_ragged_lines", boolean(false))],
        vec![("truncate_ragged_lines", Argument::Boolean(None))],
    ] {
        let refused = refusal_of(bytes, given);
        assert!(refused.contains("found more fields"), "{refused}");
    }
}

#[test]
fn raise_if_empty_refuses_an_empty_file_or_gives_no_column() {
    for given in [
        Vec::new(),
        vec![("raise_if_empty", boolean(true))],
        vec![("raise_if_empty", Argument::Boolean(None))],
    ] {
        let refused = refusal_of(b"", given);
        assert!(refused.contains("empty CSV"), "{refused}");
    }
    let read = rows_of(b"", vec![("raise_if_empty", boolean(false))]);
    assert_eq!(read.shape(), (0, 0));
    // With a `schema` and no header, the wrapper computes `False`: the file gives the columns of
    // `schema` with no row.
    let read = rows_of(
        b"",
        vec![
            ("has_header", boolean(false)),
            ("schema", columns(&[("n", DataType::Int64)])),
        ],
    );
    assert_eq!(read.get_column_names(), ["n"]);
    assert_eq!(read.height(), 0);
}

#[test]
fn ignore_errors_reads_a_value_that_does_not_parse_as_null() {
    // The dtype is inferred from the first 100 rows, which are integers, and the 101st is not.
    let mut bytes = b"n\n".to_vec();
    for _ in 0..100 {
        bytes.extend_from_slice(b"1\n");
    }
    bytes.extend_from_slice(b"x\n");
    for given in [Vec::new(), vec![("ignore_errors", boolean(false))]] {
        let refused = refusal_of(&bytes, given);
        assert!(refused.contains("could not parse"), "{refused}");
    }
    let read = integers(
        &rows_of(&bytes, vec![("ignore_errors", boolean(true))]),
        "n",
    );
    assert_eq!(read.len(), 101);
    assert_eq!(read[99], Some(1));
    assert_eq!(read[100], None);
}

/// `gzip.compress(b"n,s\n1,a\n2,b\n3,c\n", mtime=0)` of Python.
const COMPRESSED: &[u8] = &[
    0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0xcb, 0xd3, 0x29, 0xe6, 0x32, 0xd4,
    0x49, 0xe4, 0x32, 0xd2, 0x49, 0xe2, 0x32, 0xd6, 0x49, 0xe6, 0x02, 0x00, 0xb9, 0x5d, 0xad, 0x81,
    0x10, 0x00, 0x00, 0x00,
];

#[test]
fn a_compressed_file_is_read_as_its_decompressed_bytes() {
    let read = rows_of(COMPRESSED, Vec::new());
    assert_eq!(integers(&read, "n"), [Some(1), Some(2), Some(3)]);
    assert_eq!(strings(&read, "s"), some(["a", "b", "c"]));
}

/// Two rows of an integer column `n` and a string column `s`.
const TWO: &[u8] = b"n,s\n1,a\n2,b\n";

#[test]
fn schema_names_the_columns_and_their_dtypes() {
    // The columns are those of the file by their names, in the order of `schema`.
    let schema = columns(&[("s", DataType::String), ("n", DataType::Float64)]);
    let read = rows_of(TWO, vec![("schema", schema)]);
    assert_eq!(read.get_column_names(), ["s", "n"]);
    assert_eq!(dtypes(&read), [DataType::String, DataType::Float64]);
    assert_eq!(floats(&read, "n"), [Some(1.0), Some(2.0)]);
    assert_eq!(strings(&read, "s"), some(["a", "b"]));
    // With no header the names of `schema` are the columns, in order.
    let schema = columns(&[("x", DataType::Int64), ("y", DataType::String)]);
    let read = rows_of(
        b"1,a\n",
        vec![("has_header", boolean(false)), ("schema", schema)],
    );
    assert_eq!(read.get_column_names(), ["x", "y"]);
    assert_eq!(integers(&read, "x"), [Some(1)]);
}

#[test]
fn schema_overrides_replaces_the_dtype_of_the_columns_it_names() {
    let overrides = columns(&[("n", DataType::String), ("zz", DataType::Int64)]);
    let read = rows_of(TWO, vec![("schema_overrides", overrides)]);
    assert_eq!(dtypes(&read), [DataType::String, DataType::String]);
    assert_eq!(strings(&read, "n"), some(["1", "2"]));
    assert_eq!(dtypes(&rows_of(TWO, Vec::new()))[0], DataType::Int64);
}

#[test]
fn new_columns_names_the_columns_of_the_file() {
    let read = rows_of(TWO, vec![("new_columns", list(&["x", "y"]))]);
    assert_eq!(read.get_column_names(), ["x", "y"]);
    assert_eq!(integers(&read, "x"), [Some(1), Some(2)]);
    let read = rows_of(
        b"1,a\n",
        vec![
            ("has_header", boolean(false)),
            ("new_columns", list(&["x", "y"])),
        ],
    );
    assert_eq!(read.get_column_names(), ["x", "y"]);
    let refused = refusal_of(TWO, vec![("new_columns", list(&["x"]))]);
    assert!(refused.contains("new_columns"), "{refused}");
}

#[test]
fn extra_columns_drops_or_refuses_a_column_that_schema_lacks() {
    let schema = || ("schema", columns(&[("n", DataType::Int64)]));
    for given in [
        vec![schema()],
        vec![schema(), ("extra_columns", word("raise"))],
    ] {
        let refused = refusal_of(TWO, given);
        assert!(refused.contains("not specified in schema"), "{refused}");
    }
    let read = rows_of(TWO, vec![schema(), ("extra_columns", word("ignore"))]);
    assert_eq!(read.get_column_names(), ["n"]);
    assert_eq!(integers(&read, "n"), [Some(1), Some(2)]);
    // With `ignore` the wrapper truncates a longer line where `truncate_ragged_lines` is `None`.
    for given in [
        vec![("extra_columns", word("ignore"))],
        vec![
            ("extra_columns", word("ignore")),
            ("truncate_ragged_lines", Argument::Boolean(None)),
        ],
    ] {
        let read = rows_of(b"n,s\n1,a,z\n", given);
        assert_eq!(strings(&read, "s"), some(["a"]));
    }
}

#[test]
fn missing_columns_inserts_or_refuses_a_column_that_the_file_lacks() {
    let schema = || {
        (
            "schema",
            columns(&[
                ("n", DataType::Int64),
                ("s", DataType::String),
                ("y", DataType::Int64),
            ]),
        )
    };
    for given in [
        vec![schema()],
        vec![schema(), ("missing_columns", word("raise"))],
    ] {
        let refused = refusal_of(TWO, given);
        assert!(refused.contains("not found in CSV file"), "{refused}");
    }
    let read = rows_of(TWO, vec![schema(), ("missing_columns", word("insert"))]);
    assert_eq!(read.get_column_names(), ["n", "s", "y"]);
    assert_eq!(integers(&read, "y"), [None, None]);
}

/// A column `a` of the integer 1 in each of 100 rows, and then a value that is none.
fn late_value() -> Vec<u8> {
    let mut bytes = b"a\n".to_vec();
    for _ in 0..100 {
        bytes.extend_from_slice(b"1\n");
    }
    bytes.extend_from_slice(b"x\n");
    bytes
}

#[test]
fn infer_schema_and_infer_schema_length_say_which_lines_give_the_dtypes() {
    let string = |table: &DataFrame| table.column("a").expect("a").dtype() == &DataType::String;
    // The first 100 rows are integers, so the default reads `x` as an integer and refuses it.
    let refused = refusal_of(&late_value(), Vec::new());
    assert!(refused.contains("could not parse"), "{refused}");
    for length in [integer(101), Argument::PythonNone, integer(0)] {
        let read = rows_of(&late_value(), vec![("infer_schema_length", length)]);
        assert!(string(&read), "{read}");
    }
    let read = rows_of(b"a\n1\nx\n", vec![("infer_schema_length", integer(2))]);
    assert!(string(&read), "{read}");
    let refused = refusal_of(b"a\n1\nx\n", vec![("infer_schema_length", integer(1))]);
    assert!(refused.contains("could not parse"), "{refused}");
    // Without a dtype inferred, each column is a `String`, and the length is not read.
    for given in [
        vec![("infer_schema", boolean(false))],
        vec![("infer_schema", Argument::Boolean(None))],
        vec![
            ("infer_schema", boolean(false)),
            ("infer_schema_length", integer(-1)),
        ],
    ] {
        let read = rows_of(TWO, given);
        assert_eq!(dtypes(&read), [DataType::String, DataType::String]);
    }
    let read = rows_of(TWO, vec![("infer_schema", boolean(true))]);
    assert_eq!(dtypes(&read)[0], DataType::Int64);
}

#[test]
fn null_values_and_empty_string_is_null_say_which_fields_are_null() {
    let bytes = b"n,s\n1,\"NA\"\nx,-\n";
    // A quoted field is compared without its quotes.
    let read = rows_of(bytes, vec![("null_values", list(&["NA", "-", "x"]))]);
    assert_eq!(integers(&read, "n"), [Some(1), None]);
    assert_eq!(strings(&read, "s"), [None, None]);
    // One string is Python's `str`, which gives the same table as a list of one.
    let read = rows_of(b"s\nNA\nb\n", vec![("null_values", list(&["NA"]))]);
    assert_eq!(strings(&read, "s"), [None, Some("b".to_owned())]);
    let bytes = b"n,s\n1,\n2,\"\"\n";
    let read = rows_of(bytes, Vec::new());
    assert_eq!(strings(&read, "s"), [None, Some(String::new())]);
    let read = rows_of(bytes, vec![("empty_string_is_null", boolean(false))]);
    assert_eq!(strings(&read, "s"), some(["", ""]));
}

#[test]
fn try_parse_dates_parses_a_date_from_its_string() {
    let bytes = b"d\n2024-03-05\n";
    let dtype = |given| dtypes(&rows_of(bytes, given))[0].clone();
    assert_eq!(dtype(Vec::new()), DataType::String);
    assert_eq!(
        dtype(vec![("try_parse_dates", boolean(true))]),
        DataType::Date
    );
}

#[test]
fn decimal_comma_reads_a_comma_as_the_decimal_separator_of_a_float() {
    let bytes = b"n;s\n1,5;a\n";
    let semicolon = || ("separator", string(";"));
    let read = rows_of(bytes, vec![semicolon(), ("decimal_comma", boolean(true))]);
    assert_eq!(floats(&read, "n"), [Some(1.5)]);
    let read = rows_of(bytes, vec![semicolon()]);
    assert_eq!(strings(&read, "n"), some(["1,5"]));
}

#[test]
fn a_quote_char_of_none_turns_quoting_off() {
    let bytes = b"s\n\"x\"\n";
    let read = rows_of(bytes, vec![("quote_char", Argument::PythonNone)]);
    assert_eq!(strings(&read, "s"), some(["\"x\""]));
}

/// The builder refuses what Python's wrapper and binding refuse, since the worker judges no rule
/// when it reads a file.
#[test]
fn an_argument_that_python_refuses_is_refused_at_the_build() {
    for (given, words) in [
        (vec![("separator", string(""))], "single byte"),
        (vec![("separator", string("é"))], "single byte"),
        (vec![("quote_char", string("ab"))], "single byte"),
        (vec![("eol_char", string(""))], "`eol_char` cannot be empty"),
        (vec![("has_header", Argument::Boolean(None))], "`None`"),
        (vec![("ignore_errors", Argument::Boolean(None))], "`None`"),
        (vec![("skip_rows", integer(-1))], "<= n <="),
        (vec![("skip_lines", integer(-1))], "<= n <="),
        (vec![("n_rows", integer(-1))], "<= n <="),
        (vec![("skip_rows_after_header", integer(-1))], "<= n <="),
        (
            vec![
                ("row_index_name", string("i")),
                ("row_index_offset", integer(1 << 32)),
            ],
            "<= n <=",
        ),
        (
            vec![("empty_string_is_null", Argument::Boolean(None))],
            "`None`",
        ),
        (vec![("try_parse_dates", Argument::Boolean(None))], "`None`"),
        (vec![("decimal_comma", Argument::Boolean(None))], "`None`"),
        (vec![("infer_schema_length", integer(-1))], "<= n <="),
        (
            vec![
                ("extra_columns", word("ignore")),
                ("truncate_ragged_lines", boolean(false)),
            ],
            "cannot set truncate_ragged_lines=False",
        ),
    ] {
        let refused = refusal_of(ROWS, given);
        assert!(refused.contains(words), "{words}: {refused}");
    }
}
