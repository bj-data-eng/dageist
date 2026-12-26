//! The start of a query in the text form: `pl.LazyFrame()` for an empty table, and
//! `pl.select(..., eager=False)`, which the reader takes as `pl.LazyFrame().select(...)`.
//!
//! The documents are written out as the engine reads them, by hand, not made by the reader; the
//! expected strings are written by hand from the form the crate documents.

use dageist_editor::document::{Document, Start};
use dageist_engine_contract::{DocumentDtype, NamedArgument, TimeZonePolicy, Value};
use dageist_text::{Problem, ReadError, read, write};

/// A step of `entry` given `arguments`, as a document's JSON holds it.
fn step(id: &str, entry: &str, arguments: &str) -> String {
    format!(r#"{{"id":"{id}","call":{{"entry":"{entry}","arguments":{{{arguments}}}}}}}"#)
}

/// An expression whose root is the function `entry` with no argument.
fn expression(entry: &str) -> String {
    format!(r#"{{"expression":{{"root":{{"entry":"{entry}","arguments":{{}}}},"methods":[]}}}}"#)
}

/// A select of `pl.len()`.
fn select_len(id: &str) -> String {
    step(
        id,
        "LazyFrame.select",
        &format!(r#""exprs":{{"list":[{}]}}"#, expression("polars.len")),
    )
}

fn head(id: &str) -> String {
    step(id, "LazyFrame.head", r#""n":{"integer":5}"#)
}

fn concat(id: &str) -> String {
    step(
        id,
        "polars.concat",
        r#""items":{"list":[{"table":"other"}]}"#,
    )
}

/// The document of `steps` that starts from an empty table.
fn from_empty(steps: &[String]) -> Document {
    Document::read(
        &format!(
            r#"{{"version":1,"start":{{"empty":{{}}}},"steps":[{}]}}"#,
            steps.join(",")
        ),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
}

fn read_back(text: &str) -> Document {
    read(text, TimeZonePolicy::Validate).expect("read")
}

/// Checks that `held` is written as `text` and read back from it as the same document.
fn written_as(held: &Document, text: &str) {
    assert_eq!(write(held).expect("written"), text);
    assert_eq!(read_back(text), *held);
}

fn refused(text: &str) -> ReadError {
    read(text, TimeZonePolicy::Validate).expect_err("refused")
}

#[test]
fn a_query_that_starts_empty_is_written_from_pl_lazyframe() {
    written_as(&from_empty(&[]), "pl.LazyFrame()\n");
    written_as(
        &from_empty(&[select_len("select")]),
        "(\n    pl.LazyFrame()\n    .select(pl.len())\n)\n",
    );
    written_as(
        &from_empty(&[select_len("dates"), head("head")]),
        "(\n    pl.LazyFrame()\n    # step: dates\n    .select(pl.len())\n    .head(5)\n)\n",
    );
    written_as(
        &from_empty(&[select_len("select"), concat("concat")]),
        "pl.concat([pl.LazyFrame().select(pl.len()), other])\n",
    );
    written_as(
        &from_empty(&[concat("concat")]),
        "pl.concat([pl.LazyFrame(), other])\n",
    );
}

#[test]
fn a_select_of_no_frame_that_is_not_eager_is_a_select_on_an_empty_table() {
    let selected = from_empty(&[select_len("select")]);
    assert_eq!(read_back("pl.select(pl.len(), eager=False)\n"), selected);
    assert_eq!(read_back("pl.select(eager=False, *[pl.len()])\n"), selected);
    assert_eq!(selected.start(), &Start::Empty);
    assert_eq!(
        read_back("pl.select(eager=False)\n"),
        read_back("pl.LazyFrame().select()\n")
    );
    assert_eq!(
        read_back("pl.select(n=pl.len(), eager=False).head(5)\n"),
        read_back("pl.LazyFrame().select(n=pl.len()).head(5)\n")
    );
    // The name stands before `pl`, as before a function of tables, or before the step's dot.
    let named = from_empty(&[select_len("dates")]);
    assert_eq!(
        read_back("# step: dates\npl.select(pl.len(), eager=False)\n"),
        named
    );
    assert_eq!(
        read_back("(\n    pl\n    # step: dates\n    .select(pl.len(), eager=False)\n)\n"),
        named
    );
    assert_eq!(
        read_back("pl.concat([pl.select(pl.len(), eager=False), other])\n"),
        from_empty(&[select_len("select"), concat("concat")])
    );
}

#[test]
fn a_column_named_eager_is_a_column_on_a_frame() {
    let text = "pl.LazyFrame().select(eager=pl.len())\n";
    let document = read_back(text);
    assert_eq!(
        write(&document).expect("written"),
        "(\n    pl.LazyFrame()\n    .select(eager=pl.len())\n)\n"
    );
}

#[test]
fn a_select_of_no_frame_that_python_gives_as_a_dataframe_is_refused() {
    for text in [
        "pl.select(pl.len())",
        "pl.select(pl.len(), eager=True)",
        "pl.select(pl.len(), eager=None)",
        "pl.select(pl.len(), eager=0)",
        "pl.select(pl.len(), **{\"eager\": False})",
        "pl.select(pl.len(), eager=False, **{\"eager\": pl.len()})",
        "pl.concat([pl.select(pl.len()), other])",
    ] {
        let error = refused(text);
        assert!(
            matches!(error.problem(), Problem::EagerSelect),
            "{text}: {error}"
        );
    }
    assert_eq!(
        refused("pl.select(pl.len())").to_string(),
        "line 1, columns 4 to 10: `pl.select` gives a `DataFrame` unless it is given `eager=False`, and a step \
         works on a `LazyFrame`. Write `pl.LazyFrame().select(...)`"
    );
}

#[test]
fn a_frame_given_data_or_not_called_is_refused() {
    for text in [
        "pl.LazyFrame({\"a\": [1]})",
        "pl.LazyFrame(data)",
        "pl.LazyFrame(schema={\"a\": pl.Int64})",
    ] {
        let error = refused(text);
        assert!(
            matches!(error.problem(), Problem::FrameWithArguments),
            "{text}: {error}"
        );
    }
    assert!(matches!(
        refused("pl.LazyFrame").problem(),
        Problem::NotCalled
    ));
    assert!(matches!(
        refused("pl.DataFrame().select(pl.len())").problem(),
        Problem::NotOnTheFrame
    ));
    assert!(matches!(
        refused("# step: a\npl.LazyFrame()").problem(),
        Problem::MisplacedStepName
    ));
    assert!(matches!(
        refused("(\n    pl\n    # step: a\n    .LazyFrame()\n)\n").problem(),
        Problem::MisplacedStepName
    ));
}

#[test]
fn an_unknown_method_of_an_empty_table_is_named_after_its_class() {
    for (text, name) in [
        ("pl.LazyFrame().sorted()", "LazyFrame.sorted"),
        ("pl.select(eager=False).sorted()", "LazyFrame.sorted"),
        ("pl.LazyFrame().concat([other])", "LazyFrame.concat"),
        (
            "pl.concat([pl.LazyFrame(), other]).sorted()",
            "LazyFrame.sorted",
        ),
    ] {
        let error = refused(text);
        assert!(
            matches!(error.problem(), Problem::UnknownName(found) if found == name),
            "{text}: {error}"
        );
    }
}

/// The document of `steps` that starts from the reader `id` of `path`.
fn from_reader(id: &str, path: &str, steps: &[String]) -> Document {
    Document::read(
        &format!(
            r#"{{"version":1,"start":{{"reader":{{"id":"{id}","call":{{"entry":"polars.scan_parquet","arguments":{{"source":{{"path":"{path}"}}}}}}}}}},"steps":[{}]}}"#,
            steps.join(",")
        ),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
}

#[test]
fn a_query_that_starts_from_a_reader_is_written_from_the_call_of_the_reader() {
    written_as(
        &from_reader("scan_parquet", "data/a.parquet", &[]),
        "pl.scan_parquet(\"data/a.parquet\")\n",
    );
    written_as(
        &from_reader("orders", "data/a.parquet", &[head("head")]),
        "(\n    # step: orders\n    pl.scan_parquet(\"data/a.parquet\")\n    .head(5)\n)\n",
    );
    // A step of the reader's default name is named.
    written_as(
        &from_reader("scan_parquet_2", "a.parquet", &[head("head")]),
        "(\n    # step: scan_parquet_2\n    pl.scan_parquet(\"a.parquet\")\n    .head(5)\n)\n",
    );
    for path in ["data/a*.parquet", "data/one?.parquet", "set[1].parquet"] {
        written_as(
            &from_reader("scan_parquet", path, &[]),
            &format!("pl.scan_parquet(\"{path}\", glob=False)\n"),
        );
    }
    written_as(
        &from_reader("scan_parquet", "a.parquet", &[concat("concat")]),
        "pl.concat([pl.scan_parquet(\"a.parquet\"), other])\n",
    );
    written_as(
        &from_reader("a", "a.parquet", &[concat("concat")]),
        "pl.concat(\n    [\n        # step: a\n        pl.scan_parquet(\"a.parquet\"),\n        other,\n    ],\n)\n",
    );
}

#[test]
fn each_argument_of_a_reader_is_written_by_its_name_and_read_back() {
    let text = "pl.scan_parquet(\n    \"a.parquet\",\n    n_rows=2,\n    row_index_name=\"i\",\n    row_index_offset=1,\n    schema={\"n\": pl.Int64, \"s\": pl.String},\n    missing_columns=\"insert\",\n    extra_columns=\"ignore\",\n)\n";
    let held = read_back(text);
    let Start::Reader(reader) = held.start() else {
        panic!("a reader");
    };
    let given: Vec<&str> = reader
        .call()
        .arguments()
        .iter()
        .map(NamedArgument::parameter)
        .collect();
    assert_eq!(
        given,
        [
            "source",
            "n_rows",
            "row_index_name",
            "row_index_offset",
            "schema",
            "missing_columns",
            "extra_columns",
        ]
    );
    assert_eq!(write(&held).expect("written"), text);
}

#[test]
fn a_reader_is_read_from_the_forms_that_python_takes() {
    let held = from_reader("scan_parquet", "a.parquet", &[]);
    for text in [
        "pl.scan_parquet(source=\"a.parquet\")",
        "pl.scan_parquet(\"a.parquet\", glob=False)",
        "pl\n# step: scan_parquet\n.scan_parquet(\"a.parquet\")",
    ] {
        assert_eq!(read_back(&format!("(\n    {text}\n)\n")), held, "{text}");
    }
}

#[test]
fn a_reader_that_python_reads_otherwise_is_refused() {
    for text in [
        "pl.scan_parquet(\"a*.parquet\")",
        "pl.scan_parquet(\"a?.parquet\")",
        "pl.concat([pl.scan_parquet(\"a[1].parquet\"), other])",
    ] {
        let error = refused(text);
        assert!(
            matches!(error.problem(), Problem::PathIsAPattern),
            "{text}: {error}"
        );
    }
    for text in [
        "pl.scan_parquet(\"a.parquet\", glob=True)",
        "pl.scan_parquet(\"a.parquet\", glob=None)",
    ] {
        let error = refused(text);
        assert!(
            matches!(error.problem(), Problem::ExpandedPath),
            "{text}: {error}"
        );
    }
    let held = refused("pl.scan_parquet(\"a.parquet\", cache=False)");
    let held = held.to_string();
    assert!(
        held.ends_with(
            "`cache` stays at its default: the engine chooses how it reads the file. Remove the \
             argument"
        ),
        "{held}"
    );
    for text in [
        "lf.scan_parquet(\"a.parquet\")",
        "pl.scan_delta(\"a\")",
        "pl.scan_parquet",
    ] {
        refused(text);
    }
    // The reader and a step may not share a name.
    refused(
        "(\n    # step: a\n    pl.scan_parquet(\"a.parquet\")\n    # step: a\n    .head(5)\n)\n",
    );
}

/// Each argument that `scan_csv` offers is written by its name, a byte of a line end or a tab with
/// its escape and an unset Boolean as `None`, and read back.
#[test]
fn each_argument_of_a_csv_reader_is_written_by_its_name_and_read_back() {
    let text = "pl.scan_csv(\n    \"a.csv\",\n    has_header=False,\n    separator=\"\\t\",\n    comment_prefix=\"//\",\n    quote_char=\"'\",\n    skip_rows=1,\n    skip_lines=2,\n    ignore_errors=True,\n    n_rows=3,\n    encoding=\"utf8-lossy\",\n    skip_rows_after_header=4,\n    row_index_name=\"i\",\n    row_index_offset=5,\n    eol_char=\"\\n\",\n    truncate_ragged_lines=None,\n    raise_if_empty=True,\n)\n";
    let held = read_back(text);
    let Start::Reader(reader) = held.start() else {
        panic!("a reader");
    };
    let given: Vec<(&str, &Value)> = reader
        .call()
        .arguments()
        .iter()
        .map(|argument| (argument.parameter(), argument.value()))
        .collect();
    let string = |value: &str| Value::String(value.to_owned());
    assert_eq!(reader.call().entry_id(), "polars.scan_csv");
    assert_eq!(
        given,
        [
            ("source", &Value::Path("a.csv".to_owned())),
            ("has_header", &Value::Boolean(Some(false))),
            ("separator", &string("\t")),
            ("comment_prefix", &string("//")),
            ("quote_char", &string("'")),
            ("skip_rows", &Value::Integer(1)),
            ("skip_lines", &Value::Integer(2)),
            ("ignore_errors", &Value::Boolean(Some(true))),
            ("n_rows", &Value::Integer(3)),
            ("encoding", &Value::Choice("utf8-lossy".to_owned())),
            ("skip_rows_after_header", &Value::Integer(4)),
            ("row_index_name", &string("i")),
            ("row_index_offset", &Value::Integer(5)),
            ("eol_char", &string("\n")),
            ("truncate_ragged_lines", &Value::Boolean(None)),
            ("raise_if_empty", &Value::Boolean(Some(true))),
        ]
    );
    written_as(&held, text);
    written_as(
        &read_back("pl.scan_csv(\"a*.csv\", glob=False)\n"),
        "pl.scan_csv(\"a*.csv\", glob=False)\n",
    );
}

/// The arguments of the reader of `held`, each by its parameter.
fn reader_arguments(held: &Document) -> Vec<(&str, &Value)> {
    let Start::Reader(reader) = held.start() else {
        panic!("a reader");
    };
    reader
        .call()
        .arguments()
        .iter()
        .map(|argument| (argument.parameter(), argument.value()))
        .collect()
}

fn dtype(word: &str) -> Value {
    Value::Dtype(
        DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype of a document"),
    )
}

/// Each argument of `scan_csv` that names, fills and types its columns is written by its name and
/// read back: a `schema` as a dict, a list of strings as a list or, for `null_values` of one
/// string, as that string, and `None` as `None`.
#[test]
fn each_argument_of_the_columns_of_a_csv_reader_is_written_by_its_name_and_read_back() {
    let text = "pl.scan_csv(\n    \"a.csv\",\n    quote_char=None,\n    schema={\"n\": pl.Int64, \"d\": pl.Datetime(time_unit='ms', time_zone='Europe/Berlin')},\n    null_values=\"NA\",\n    empty_string_is_null=False,\n    infer_schema=False,\n    infer_schema_length=None,\n    try_parse_dates=True,\n    new_columns=[\"x\"],\n    decimal_comma=True,\n    extra_columns=\"ignore\",\n    missing_columns=\"insert\",\n)\n";
    let held = read_back(text);
    let string = |value: &str| Value::String(value.to_owned());
    let key = |name: &str| Value::Columns(vec![name.to_owned()]);
    let schema = Value::Pairs(vec![
        (key("n"), dtype("Int64")),
        (
            key("d"),
            dtype("Datetime(time_unit='ms', time_zone='Europe/Berlin')"),
        ),
    ]);
    assert_eq!(
        reader_arguments(&held),
        [
            ("source", &Value::Path("a.csv".to_owned())),
            ("quote_char", &Value::None),
            ("schema", &schema),
            ("null_values", &Value::List(vec![string("NA")])),
            ("empty_string_is_null", &Value::Boolean(Some(false))),
            ("infer_schema", &Value::Boolean(Some(false))),
            ("infer_schema_length", &Value::None),
            ("try_parse_dates", &Value::Boolean(Some(true))),
            ("new_columns", &Value::List(vec![string("x")])),
            ("decimal_comma", &Value::Boolean(Some(true))),
            ("extra_columns", &Value::Choice("ignore".to_owned())),
            ("missing_columns", &Value::Choice("insert".to_owned())),
        ]
    );
    written_as(&held, text);
    let text = "pl.scan_csv(\n    \"a.csv\",\n    schema_overrides={\"n\": pl.String},\n    null_values=[\"NA\", \"-\"],\n    infer_schema_length=10000,\n)\n";
    let held = read_back(text);
    assert_eq!(
        reader_arguments(&held),
        [
            ("source", &Value::Path("a.csv".to_owned())),
            (
                "schema_overrides",
                &Value::Pairs(vec![(key("n"), dtype("String"))])
            ),
            ("null_values", &Value::List(vec![string("NA"), string("-")])),
            ("infer_schema_length", &Value::Integer(10000)),
        ]
    );
    written_as(&held, text);
}

/// The list of `schema_overrides` and the dict of `null_values` are refused as forms that dageist
/// does not offer yet, a string of `new_columns` as Python refuses it, and `None` where a
/// parameter does not take it.
#[test]
fn a_form_of_an_argument_of_a_csv_reader_that_is_not_offered_is_refused() {
    for (text, message) in [
        (
            "pl.scan_csv(\"a.csv\", schema_overrides=[pl.Int64, pl.String])",
            "`schema_overrides` takes a dict, not a list, which dageist does not offer yet",
        ),
        (
            "pl.scan_csv(\"a.csv\", null_values={\"n\": \"NA\"})",
            "`null_values` takes a list of strings, not a dict, which dageist does not offer yet",
        ),
    ] {
        let error = refused(text).to_string();
        assert!(error.ends_with(message), "{error}");
    }
    let error = refused("pl.scan_csv(\"a.csv\", new_columns=\"ab\")");
    assert!(
        matches!(
            error.problem(),
            Problem::Form {
                expects: "a list of strings",
                ..
            }
        ),
        "{error}"
    );
    for text in [
        "pl.scan_csv(\"a.csv\", n_rows=None)",
        "pl.scan_csv(\"a.csv\", separator=None)",
    ] {
        refused(text);
    }
}

/// `scan_ipc` and `scan_lines` are written by their names with each argument that they offer, a
/// path that Python reads as a pattern with `glob=False`, and read back.
#[test]
fn each_argument_of_an_ipc_or_lines_reader_is_written_by_its_name_and_read_back() {
    let string = |value: &str| Value::String(value.to_owned());
    let path = |value: &str| Value::Path(value.to_owned());
    let integer = Value::Integer;
    for (text, entry, expected) in [
        (
            "pl.scan_ipc(\"a.arrow\", n_rows=2, row_index_name=\"i\", row_index_offset=1)\n",
            "polars.scan_ipc",
            vec![
                ("source", path("a.arrow")),
                ("n_rows", integer(2)),
                ("row_index_name", string("i")),
                ("row_index_offset", integer(1)),
            ],
        ),
        (
            "pl.scan_ipc(\"a[1].arrow\", glob=False)\n",
            "polars.scan_ipc",
            vec![("source", path("a[1].arrow"))],
        ),
        (
            "pl.scan_lines(\"a.txt\", name=\"text\", n_rows=0, row_index_name=\"line\")\n",
            "polars.scan_lines",
            vec![
                ("source", path("a.txt")),
                ("name", string("text")),
                ("n_rows", integer(0)),
                ("row_index_name", string("line")),
            ],
        ),
        (
            "pl.scan_lines(\"a*.txt\", glob=False)\n",
            "polars.scan_lines",
            vec![("source", path("a*.txt"))],
        ),
    ] {
        let held = read_back(text);
        let Start::Reader(reader) = held.start() else {
            panic!("a reader");
        };
        assert_eq!(reader.call().entry_id(), entry);
        let given: Vec<(&str, Value)> = reader_arguments(&held)
            .into_iter()
            .map(|(name, value)| (name, value.clone()))
            .collect();
        assert_eq!(given, expected, "{text}");
        written_as(&held, text);
    }
}

/// `scan_ndjson` is written by its name with each argument that it offers, and read back.
#[test]
fn each_argument_of_a_json_lines_reader_is_written_by_its_name_and_read_back() {
    let text = "pl.scan_ndjson(\n    \"a.ndjson\",\n    schema_overrides={\"d\": pl.Date},\n    infer_schema_length=None,\n    n_rows=2,\n    row_index_name=\"i\",\n    row_index_offset=1,\n    ignore_errors=True,\n)\n";
    let held = read_back(text);
    let key = |name: &str| Value::Columns(vec![name.to_owned()]);
    let overrides = Value::Pairs(vec![(key("d"), dtype("Date"))]);
    assert_eq!(
        reader_arguments(&held),
        [
            ("source", &Value::Path("a.ndjson".to_owned())),
            ("schema_overrides", &overrides),
            ("infer_schema_length", &Value::None),
            ("n_rows", &Value::Integer(2)),
            ("row_index_name", &Value::String("i".to_owned())),
            ("row_index_offset", &Value::Integer(1)),
            ("ignore_errors", &Value::Boolean(Some(true))),
        ]
    );
    written_as(&held, text);
    // A `schema` of no column, and a length.
    written_as(
        &read_back("pl.scan_ndjson(\"a.ndjson\", schema={}, infer_schema_length=1)\n"),
        "pl.scan_ndjson(\"a.ndjson\", schema={}, infer_schema_length=1)\n",
    );
}

/// `scan_ndjson` has no `glob`, so a path that holds a pattern character is written with each one
/// in brackets, which Python reads as the name of the file, and read back as that name.
#[test]
fn a_path_of_json_lines_is_written_with_its_pattern_characters_in_brackets() {
    for (path, written) in [
        ("a*.ndjson", "a[*].ndjson"),
        ("one?.ndjson", "one[?].ndjson"),
        ("set[1].ndjson", "set[[]1].ndjson"),
        ("open[", "open[[]"),
        ("[]", "[[]]"),
        ("[*]", "[[][*]]"),
        ("d[1]/a*?.ndjson", "d[[]1]/a[*][?].ndjson"),
        ("close].ndjson", "close].ndjson"),
    ] {
        let held = from_json_lines(path);
        let text = format!("pl.scan_ndjson(\"{written}\")\n");
        written_as(&held, &text);
        let Start::Reader(reader) = read_back(&text).start().clone() else {
            panic!("a reader");
        };
        assert_eq!(
            reader.call().argument("source"),
            Some(&Value::Path(path.to_owned())),
            "{text}"
        );
    }
    // As the first table of a function of tables.
    let held = read_back("pl.concat([pl.scan_ndjson(\"a[*].ndjson\"), other])\n");
    let Start::Reader(reader) = held.start() else {
        panic!("a reader");
    };
    assert_eq!(
        reader.call().argument("source"),
        Some(&Value::Path("a*.ndjson".to_owned()))
    );
    written_as(
        &held,
        "pl.concat([pl.scan_ndjson(\"a[*].ndjson\"), other])\n",
    );
}

/// The document of a query that starts from a `scan_ndjson` of `path`.
fn from_json_lines(path: &str) -> Document {
    Document::read(
        &format!(
            r#"{{"version":1,"start":{{"reader":{{"id":"scan_ndjson","call":{{"entry":"polars.scan_ndjson","arguments":{{"source":{{"path":"{path}"}}}}}}}}}},"steps":[]}}"#
        ),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
}

#[test]
fn a_path_of_json_lines_that_python_reads_as_a_pattern_is_refused() {
    for text in [
        "pl.scan_ndjson(\"a*.ndjson\")",
        "pl.scan_ndjson(\"a?.ndjson\")",
        "pl.scan_ndjson(\"a[1].ndjson\")",
        "pl.scan_ndjson(\"a[*.ndjson\")",
        "pl.scan_ndjson(\"a[].ndjson\")",
        "pl.scan_ndjson(\"a[]].ndjson\")",
        "pl.scan_ndjson(\"a[**].ndjson\")",
        "pl.scan_ndjson(\"a[*]*.ndjson\")",
        "pl.concat([pl.scan_ndjson(\"a[1].ndjson\"), other])",
    ] {
        let error = refused(text);
        assert!(
            matches!(
                error.problem(),
                Problem::PathHoldsAPattern {
                    entry: "polars.scan_ndjson"
                }
            ),
            "{text}: {error}"
        );
        assert!(
            error
                .to_string()
                .ends_with("Write `[*]`, `[?]` or `[[]` for a character of the file's name"),
            "{error}"
        );
    }
    // Python's `scan_ndjson` has no `glob`.
    for text in [
        "pl.scan_ndjson(\"a.ndjson\", glob=False)",
        "pl.scan_ndjson(\"a.ndjson\", glob=True)",
    ] {
        let error = refused(text);
        assert!(
            matches!(error.problem(), Problem::Refused(_)),
            "{text}: {error}"
        );
    }
}
