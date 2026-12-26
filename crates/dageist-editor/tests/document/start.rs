//! The start of a query: what a document reads and writes of it, where a malformed one is
//! refused, that each edit of the steps keeps it, and which file a reader reads.

use std::path::Path;

use dageist_editor::catalog::StepFrame;
use dageist_editor::document::{
    Cause, Document, DocumentRefusal, ReadError, Reader, Start, reader_file,
};
use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, Inputs, Location, NamedArgument, RefusalSource, Rule, Segment,
    StepId, TimeZonePolicy, Value,
};
use serde_json::{Value as Json, json};

use crate::support::{
    RequestContext, call, document, engine_context, expression_from, schema, step,
};

fn read(text: &Json) -> Document {
    Document::read(&text.to_string(), TimeZonePolicy::Validate).expect("a document")
}

/// The document that starts from an empty table and has `steps`.
fn from_empty(steps: Vec<Json>) -> Json {
    json!({ "version": 1, "start": { "empty": {} }, "steps": steps })
}

fn refused(start: &Json) -> DocumentRefusal {
    let text = json!({ "version": 1, "start": start, "steps": [] }).to_string();
    match Document::read(&text, TimeZonePolicy::Validate) {
        Err(ReadError::Refused(refusal)) => refusal,
        other => panic!("not refused: {other:?} for {text}"),
    }
}

fn head(id: &str, n: i64) -> Json {
    step(id, "LazyFrame.head", json!({ "n": { "integer": n } }))
}

fn json_of(document: &Document) -> Json {
    serde_json::from_str(&document.write()).expect("JSON")
}

#[test]
fn a_document_with_an_empty_start_reads_back_as_the_same_document() {
    let text = from_empty(vec![head("h", 1)]);
    let document = read(&text);
    assert_eq!(document.start(), &Start::Empty);
    assert_eq!(json_of(&document), text);
    // The keys are written in the order of the version, the start and the steps.
    assert!(
        document
            .write()
            .starts_with(r#"{"version":1,"start":{"empty":{}},"steps":["#),
        "{}",
        document.write()
    );
    assert_eq!(
        &Document::read(&document.write_indented(), TimeZonePolicy::Validate).expect("a document"),
        &document
    );
}

#[test]
fn a_document_without_a_start_begins_with_the_connected_table_and_writes_no_start() {
    let text = json!({ "version": 1, "steps": [head("h", 1)] });
    let document = read(&text);
    assert_eq!(document.start(), &Start::ConnectedTable);
    assert_eq!(json_of(&document), text);
    assert_ne!(document, read(&from_empty(vec![head("h", 1)])));
}

#[test]
fn a_method_gives_the_same_steps_with_a_start() {
    let connected = read(&json!({ "version": 1, "steps": [head("h", 1)] }));
    let empty = connected.with_start(Start::Empty).expect("an empty table");
    assert_eq!(empty, read(&from_empty(vec![head("h", 1)])));
    assert_eq!(
        empty
            .with_start(Start::ConnectedTable)
            .expect("the connected table"),
        connected
    );
}

#[test]
fn a_start_that_is_no_start_is_refused_at_the_start() {
    let at_the_start = Location::of_start();
    let inside = Location::of_start().then(Segment::Parameter("empty".to_owned()));
    for (start, location) in [
        (json!(null), &at_the_start),
        (json!("empty"), &at_the_start),
        (json!({}), &at_the_start),
        (json!({ "empty": {}, "reader": {} }), &at_the_start),
        (json!({ "reader": null }), &at_the_start),
        (json!({ "connected_table": {} }), &at_the_start),
        (json!({ "empty": null }), &inside),
        (json!({ "empty": { "rows": 3 } }), &inside),
    ] {
        let refusal = refused(&start);
        assert_eq!(refusal.location(), location, "{start}: {refusal}");
        assert!(refusal.location().is_of_start(), "{start}");
        assert_eq!(refusal.location().step_index(), None, "{start}");
    }
    assert!(matches!(
        refused(&json!({ "connected_table": {} })).cause(),
        Cause::UnknownStart(word) if word == "connected_table"
    ));
    assert!(matches!(refused(&json!({})).cause(), Cause::StartKeys(0)));
    assert_eq!(
        refused(&json!({ "empty": { "rows": 3 } }))
            .location()
            .to_string(),
        "the start, empty"
    );
    assert_eq!(Location::of_start().to_string(), "the start");
    // A step before the start, which only a hand-made request names, is separated from it.
    assert_eq!(
        Location::of_start().in_step(0, None).to_string(),
        "step number 1, the start"
    );
}

#[test]
fn each_edit_of_the_steps_keeps_the_start() {
    let document = read(&from_empty(vec![head("h", 1), head("i", 2)]));
    let first = Location::of_step(0, Some(document.steps()[0].id().clone()));
    let second = Location::of_step(1, Some(document.steps()[1].id().clone()));
    let frame = StepFrame {
        schema: None,
        columns: &[],
        tables: &[],
    };
    let count = first.clone().then(Segment::Parameter("n".to_owned()));
    let edited = [
        ("add", document.add_step(2, "LazyFrame.reverse", &frame)),
        (
            "swap",
            document.swap_step(&first, "LazyFrame.reverse", &frame),
        ),
        ("remove", document.remove_step(&first)),
        ("move", document.move_step(&second, 0)),
        (
            "set an argument",
            document.set_argument(&count, Value::Integer(3)),
        ),
        ("clear an argument", document.clear_argument(&count)),
    ];
    for (name, edit) in edited {
        let edit = edit.unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_ne!(edit, document, "{name}");
        assert_eq!(edit.start(), &Start::Empty, "{name}");
        assert_eq!(read(&json_of(&edit)), edit, "{name}");
    }
}

#[test]
fn a_location_at_the_start_names_no_step_to_edit() {
    let document = read(&from_empty(vec![head("h", 1)]));
    let error = document
        .remove_step(&Location::of_start())
        .expect_err("the start is no step");
    assert!(
        matches!(
            error.problem(),
            dageist_editor::document::EditProblem::NoStep { steps: 1 }
        ),
        "{error}"
    );
}

/// A reader's start of the file at `path`, under the identifier `id`.
fn reader(id: &str, path: &str) -> Json {
    json!({ "reader": { "id": id, "call": {
        "entry": "polars.scan_parquet",
        "arguments": { "source": { "path": path } },
    } } })
}

/// The document of `steps` that starts from a reader.
fn from_reader(id: &str, steps: Vec<Json>) -> Json {
    json!({ "version": 1, "start": reader(id, "data/a.parquet"), "steps": steps })
}

#[test]
fn a_document_with_a_reader_reads_back_as_the_same_document() {
    let text = from_reader("scan_parquet", vec![head("h", 1)]);
    let document = read(&text);
    let Start::Reader(read_by) = document.start() else {
        panic!("a reader: {:?}", document.start());
    };
    assert_eq!(read_by.id().as_str(), "scan_parquet");
    assert_eq!(read_by.call().entry_id(), "polars.scan_parquet");
    assert_eq!(
        read_by.call().argument("source"),
        Some(&Value::Path("data/a.parquet".to_owned()))
    );
    assert_eq!(json_of(&document), text);
    assert_eq!(
        &Document::read(&document.write_indented(), TimeZonePolicy::Validate).expect("a document"),
        &document
    );
    // Admission does not judge the text of the path, so a path that a rule refuses still opens.
    let refused_path = json!({ "version": 1, "start": reader("r", "../a.parquet"), "steps": [] });
    assert_eq!(json_of(&read(&refused_path)), refused_path);
}

#[test]
fn a_reader_that_the_catalogue_refuses_is_refused_at_the_start() {
    let at_the_start = Location::of_start();
    let at_low_memory = Location::of_start().then(Segment::Parameter("low_memory".to_owned()));
    let at_n_rows = Location::of_start().then(Segment::Parameter("n_rows".to_owned()));
    let call = |entry: &str, arguments: Json| json!({ "reader": { "id": "r", "call": { "entry": entry, "arguments": arguments } } });
    for (start, location) in [
        (json!({ "reader": {} }), &at_the_start),
        (json!({ "reader": { "id": "", "call": {} } }), &at_the_start),
        // A step entry is no reader, and a reader of no entry of the catalogue neither.
        (call("LazyFrame.head", json!({})), &at_the_start),
        (call("polars.scan_delta", json!({})), &at_the_start),
        (
            call(
                "polars.scan_parquet",
                json!({ "low_memory": { "boolean": true } }),
            ),
            &at_low_memory,
        ),
        (
            call(
                "polars.scan_parquet",
                json!({ "n_rows": { "string": "1" } }),
            ),
            &at_n_rows,
        ),
    ] {
        let refusal = refused(&start);
        assert_eq!(refusal.location(), location, "{start}: {refusal}");
    }
    assert_eq!(
        refused(&call(
            "polars.scan_parquet",
            json!({ "low_memory": { "boolean": true } })
        ))
        .to_string(),
        "the start, low_memory: `low_memory` stays at its default: the engine chooses how it \
         reads the file. Remove the argument"
    );
    // A reader is no step.
    let step_reader = json!({ "version": 1, "steps": [step(
        "s",
        "polars.scan_parquet",
        json!({ "source": { "path": "a.parquet" } }),
    )] });
    assert!(matches!(
        Document::read(&step_reader.to_string(), TimeZonePolicy::Validate),
        Err(ReadError::Refused(refusal)) if matches!(refusal.cause(), Cause::WrongPosition { .. })
    ));
}

#[test]
fn the_identifiers_of_the_reader_and_of_the_steps_are_unique_together() {
    let text = from_reader("h", vec![head("h", 1)]).to_string();
    let Err(ReadError::Refused(refusal)) = Document::read(&text, TimeZonePolicy::Validate) else {
        panic!("the reader and the step share an identifier");
    };
    assert!(matches!(refusal.cause(), Cause::DuplicateStep(id) if id.as_str() == "h"));
    assert_eq!(refusal.location().step_index(), Some(0));

    let document = read(&from_reader("head", vec![]));
    let Start::Reader(read_by) = document.start() else {
        panic!("a reader");
    };
    let taken = read(&json!({ "version": 1, "steps": [head("head", 1)] }))
        .with_start(Start::Reader(read_by.clone()));
    assert!(matches!(
        taken.expect_err("a step has the identifier").cause(),
        Cause::DuplicateStep(_)
    ));

    // A new step skips the identifier of the reader.
    let frame = StepFrame {
        schema: None,
        columns: &[],
        tables: &[],
    };
    let added = document
        .add_step(0, "LazyFrame.head", &frame)
        .expect("a head");
    assert_eq!(added.steps()[0].id().as_str(), "head_2");
    assert_eq!(added.start(), document.start());
}

#[test]
fn each_edit_of_the_steps_keeps_the_reader() {
    let document = read(&from_reader("r", vec![head("h", 1), head("i", 2)]));
    let first = Location::of_step(0, Some(document.steps()[0].id().clone()));
    let count = first.clone().then(Segment::Parameter("n".to_owned()));
    for edit in [
        document.remove_step(&first),
        document.move_step(&first, 1),
        document.set_argument(&count, Value::Integer(3)),
    ] {
        let edit = edit.expect("an edit of the steps");
        assert_eq!(edit.start(), document.start());
        assert_eq!(read(&json_of(&edit)), edit);
    }
}

#[test]
fn a_reader_reads_the_file_of_its_path_inside_the_folder_of_the_workspace() {
    let call = |arguments: Vec<NamedArgument>| Call::from_parts("polars.scan_parquet", arguments);
    let source = |path: &str| {
        call(vec![NamedArgument::new(
            "source",
            Value::Path(path.to_owned()),
        )])
    };
    let folder = Path::new("/workspace");
    assert_eq!(
        reader_file(&source("data/a.parquet"), Some(folder)).expect("a file"),
        Path::new("/workspace/data/a.parquet")
    );
    assert_eq!(
        reader_file(&source("/elsewhere/a.parquet"), None).expect("a file"),
        Path::new("/elsewhere/a.parquet")
    );
    for (path, folder, rule) in [
        ("", Some(folder), Rule::PathIsNotEmpty),
        ("s3://bucket/a.parquet", Some(folder), Rule::PathIsNotAUrl),
        ("sales:q1.parquet", Some(folder), Rule::PathIsNotAUrl),
        (
            "~/a.parquet",
            Some(folder),
            Rule::PathDoesNotBeginWithATilde,
        ),
        ("~a.parquet", Some(folder), Rule::PathDoesNotBeginWithATilde),
        ("data/../a.parquet", Some(folder), Rule::PathHasNoParentPart),
        ("./a.parquet", Some(folder), Rule::RelativePathHasPlainParts),
        ("data/a.parquet", None, Rule::RelativePathNeedsAWorkspace),
    ] {
        let refused = reader_file(&source(path), folder).expect_err(path);
        assert_eq!(refused.location().to_string(), "the start, source");
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(rule),
            "{path:?}: {refused}"
        );
    }
    let missing = reader_file(&call(Vec::new()), Some(folder)).expect_err("no source");
    assert_eq!(missing.refusal().source(), RefusalSource::Structure);
    assert_eq!(
        missing.to_string(),
        "the start, source: Required parameter `source` is not set"
    );
    assert_eq!(
        reader_file(&source(""), Some(folder))
            .expect_err("an empty path")
            .to_string(),
        "the start, source: A path must not be empty. Write the path of a file."
    );
}

/// A rule refuses a value of an argument that is wrong whatever the file holds, and takes the
/// values at each side of its edges. Admission of a document takes each of them.
#[test]
fn a_reader_refuses_each_argument_that_is_wrong_whatever_the_file_holds() {
    let call = |arguments: Vec<(&str, Value)>| {
        let mut given = vec![NamedArgument::new(
            "source",
            Value::Path("/workspace/a.parquet".to_owned()),
        )];
        given.extend(
            arguments
                .into_iter()
                .map(|(name, value)| NamedArgument::new(name, value)),
        );
        Call::from_parts("polars.scan_parquet", given)
    };
    let int64 = || {
        Value::Dtype(
            DocumentDtype::parse("Int64", TimeZonePolicy::Validate).expect("a dtype of a document"),
        )
    };
    let schema = |names: &[&str]| {
        Value::Pairs(
            names
                .iter()
                .map(|name| (Value::Columns(vec![(*name).to_owned()]), int64()))
                .collect(),
        )
    };
    let index = || ("row_index_name", Value::String("i".to_owned()));
    let offset = |offset| ("row_index_offset", Value::Integer(offset));

    for taken in [
        vec![("n_rows", Value::Integer(0))],
        vec![("n_rows", Value::Integer(i64::MAX))],
        vec![index(), offset(0)],
        vec![index(), offset(i64::from(u32::MAX))],
        // Without a name there is no row index, and Polars does not read the offset.
        vec![offset(-1)],
        vec![offset(1 << 32)],
        vec![("schema", schema(&["n", "s"]))],
        vec![("schema", schema(&[]))],
        vec![index(), ("schema", schema(&["n", "s"]))],
        // Without `schema`, a name of the row index that is a column of the file is Polars' to
        // refuse, since the file decides it.
        vec![("row_index_name", Value::String("n".to_owned()))],
    ] {
        let call = call(taken);
        reader_file(&call, None).unwrap_or_else(|refused| panic!("{call:?}: {refused}"));
    }

    for (arguments, rule, at, case) in [
        (
            vec![("n_rows", Value::Integer(-1))],
            Rule::RowCountIsUnsigned,
            "the start, n_rows",
            "`n_rows` is `-1`.",
        ),
        (
            vec![index(), offset(-1)],
            Rule::RowIndexOffsetFitsTheIndex,
            "the start, row_index_offset",
            "`row_index_offset` is `-1`.",
        ),
        (
            vec![index(), offset(1 << 32)],
            Rule::RowIndexOffsetFitsTheIndex,
            "the start, row_index_offset",
            "`row_index_offset` is `4294967296`.",
        ),
        (
            vec![("schema", schema(&["n", "s", "n"]))],
            Rule::SchemaColumnsAreNamedOnce,
            "the start, schema entry 3 key",
            "`schema` names `n` twice.",
        ),
        (
            vec![
                ("row_index_name", Value::String("s".to_owned())),
                ("schema", schema(&["n", "s"])),
                ("extra_columns", Value::Choice("ignore".to_owned())),
            ],
            Rule::RowIndexNameIsNoSchemaColumn,
            "the start, row_index_name",
            "`schema` has the column `s`.",
        ),
    ] {
        let refused = reader_file(&call(arguments), None).expect_err(case);
        assert_eq!(refused.location().to_string(), at, "{refused}");
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(rule),
            "{refused}"
        );
        assert!(refused.to_string().ends_with(case), "{refused}");
    }
}

/// The call of `polars.scan_csv` of a file with `arguments` beside its source.
fn csv_reader(arguments: Vec<(&str, Value)>) -> Call {
    let mut given = vec![NamedArgument::new(
        "source",
        Value::Path("/workspace/a.csv".to_owned()),
    )];
    given.extend(
        arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value)),
    );
    Call::from_parts("polars.scan_csv", given)
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// The dtype that a document writes as `word`.
fn dtype(word: &str) -> Value {
    Value::Dtype(
        DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype of a document"),
    )
}

/// The pairs of a column and the dtype of each word, as `schema` and `schema_overrides` hold
/// them.
fn columns(columns: &[(&str, &str)]) -> Value {
    Value::Pairs(
        columns
            .iter()
            .map(|(name, word)| (Value::Columns(vec![(*name).to_owned()]), dtype(word)))
            .collect(),
    )
}

fn strings(values: &[&str]) -> Value {
    Value::List(values.iter().map(|value| text(value)).collect())
}

fn word(value: &str) -> Value {
    Value::Choice(value.to_owned())
}

fn flag(value: bool) -> Value {
    Value::Boolean(Some(value))
}

/// The rules on the columns and dtypes of a CSV take the arguments at each side of their edges.
#[test]
fn a_csv_reader_takes_the_columns_and_dtypes_at_the_edges_of_its_rules() {
    let bound = 1_000_000;
    for taken in [
        // `None` turns quoting off, so it differs from each byte.
        vec![("quote_char", Value::None), ("separator", text("\""))],
        vec![("quote_char", Value::None), ("eol_char", text("\""))],
        vec![("infer_schema_length", Value::None)],
        vec![("infer_schema_length", Value::Integer(0))],
        vec![("infer_schema_length", Value::Integer(bound))],
        // Polars reads no length where it infers no dtype, and Python passes none on.
        vec![
            ("infer_schema", flag(false)),
            ("infer_schema_length", Value::Integer(bound + 1)),
        ],
        vec![
            ("infer_schema", Value::Boolean(None)),
            ("infer_schema_length", Value::Integer(-1)),
        ],
        vec![
            ("schema", columns(&[("n", "Int64")])),
            ("infer_schema_length", Value::Integer(i64::MAX)),
        ],
        vec![("extra_columns", word("ignore"))],
        vec![
            ("extra_columns", word("ignore")),
            ("truncate_ragged_lines", flag(true)),
        ],
        vec![
            ("extra_columns", word("ignore")),
            ("truncate_ragged_lines", Value::Boolean(None)),
        ],
        vec![
            ("extra_columns", word("raise")),
            ("truncate_ragged_lines", flag(false)),
        ],
        vec![("schema", columns(&[("n", "Int64"), ("s", "String")]))],
        vec![("schema", columns(&[]))],
        vec![("schema_overrides", columns(&[("n", "Float64")]))],
        vec![(
            "schema",
            columns(&[
                ("d", "Date"),
                ("t", "Time"),
                ("z", "Datetime(time_unit='ms', time_zone='Europe/Berlin')"),
            ]),
        )],
        vec![("new_columns", strings(&["x", "y"]))],
        vec![("new_columns", strings(&[]))],
        // Beside `schema`, Polars reads the names of `new_columns` where the file has a header.
        vec![
            ("schema", columns(&[("x", "Int64")])),
            ("new_columns", strings(&["x"])),
        ],
        vec![
            ("has_header", flag(true)),
            ("schema", columns(&[("x", "Int64")])),
            ("new_columns", strings(&["x"])),
        ],
        // Without `schema` it reads them without a header too, and an empty list holds no name.
        vec![
            ("has_header", flag(false)),
            ("new_columns", strings(&["x"])),
        ],
        vec![
            ("has_header", flag(false)),
            ("schema", columns(&[("x", "Int64")])),
            ("new_columns", strings(&[])),
        ],
        vec![("null_values", strings(&["NA", "NA"]))],
        // Polars refuses a row index named as a column of the file itself.
        vec![
            ("row_index_name", text("n")),
            ("schema_overrides", columns(&[("n", "Int64")])),
        ],
        vec![
            ("row_index_name", text("i")),
            ("schema", columns(&[("n", "Int64")])),
        ],
    ] {
        let call = csv_reader(taken);
        reader_file(&call, None).unwrap_or_else(|refused| panic!("{call:?}: {refused}"));
    }
}

#[test]
fn a_csv_reader_refuses_each_column_dtype_and_length_that_is_wrong_whatever_the_file_holds() {
    use Rule::{
        IgnoredExtraColumnsAreTruncated, InferSchemaLengthIsBounded, NewColumnsAreNamedOnce,
        NewColumnsBesideSchemaNeedAHeader, ReaderReadsTheDtype, RowCountIsUnsigned,
        RowIndexNameIsNoSchemaColumn, SchemaColumnsAreNamedOnce, SchemaOverridesStandWithoutSchema,
    };

    let length = |length| ("infer_schema_length", Value::Integer(length));
    for (arguments, rule, at, case) in [
        (
            vec![length(-1)],
            RowCountIsUnsigned,
            "infer_schema_length",
            "`infer_schema_length` is `-1`.",
        ),
        (
            // Python converts the length beside a `schema` too.
            vec![("schema", columns(&[])), length(-1)],
            RowCountIsUnsigned,
            "infer_schema_length",
            "`infer_schema_length` is `-1`.",
        ),
        (
            vec![length(1_000_001)],
            InferSchemaLengthIsBounded,
            "infer_schema_length",
            "`infer_schema_length` is `1000001`.",
        ),
        (
            vec![("infer_schema", flag(true)), length(i64::MAX)],
            InferSchemaLengthIsBounded,
            "infer_schema_length",
            "`infer_schema_length` is `9223372036854775807`.",
        ),
        (
            vec![
                ("extra_columns", word("ignore")),
                ("truncate_ragged_lines", flag(false)),
            ],
            IgnoredExtraColumnsAreTruncated,
            "truncate_ragged_lines",
            "Remove `truncate_ragged_lines`, or write `True`.",
        ),
        (
            vec![("schema", columns(&[("n", "Int64"), ("n", "String")]))],
            SchemaColumnsAreNamedOnce,
            "schema entry 2 key",
            "`schema` names `n` twice.",
        ),
        (
            vec![(
                "schema_overrides",
                columns(&[("s", "String"), ("n", "Int64"), ("s", "String")]),
            )],
            SchemaColumnsAreNamedOnce,
            "schema_overrides entry 3 key",
            "`schema_overrides` names `s` twice.",
        ),
        (
            vec![
                ("schema_overrides", columns(&[])),
                ("schema", columns(&[("n", "Int64")])),
            ],
            SchemaOverridesStandWithoutSchema,
            "schema_overrides",
            "The call gives both `schema` and `schema_overrides`.",
        ),
        (
            vec![("new_columns", strings(&["x", "y", "x"]))],
            NewColumnsAreNamedOnce,
            "new_columns item 3",
            "`new_columns` names `x` twice.",
        ),
        (
            vec![
                ("has_header", flag(false)),
                ("schema", columns(&[("a", "Int64"), ("b", "Int64")])),
                ("new_columns", strings(&["b", "a"])),
            ],
            NewColumnsBesideSchemaNeedAHeader,
            "new_columns",
            "The call gives both `new_columns` and `schema`, and `has_header` is `False`.",
        ),
        (
            // A list of one name, and a `schema` of no column.
            vec![
                ("has_header", flag(false)),
                ("schema", columns(&[])),
                ("new_columns", strings(&["x"])),
            ],
            NewColumnsBesideSchemaNeedAHeader,
            "new_columns",
            "The call gives both `new_columns` and `schema`, and `has_header` is `False`.",
        ),
        (
            vec![("schema", columns(&[("n", "Int64"), ("z", "Null")]))],
            ReaderReadsTheDtype,
            "schema entry 2 value",
            "`schema` of `scan_csv` gives `z` the dtype `Null`.",
        ),
        (
            vec![(
                "schema_overrides",
                columns(&[("d", "Duration(time_unit='ns')")]),
            )],
            ReaderReadsTheDtype,
            "schema_overrides entry 1 value",
            "`schema_overrides` of `scan_csv` gives `d` the dtype `Duration(time_unit='ns')`.",
        ),
        (
            vec![("schema", columns(&[("l", "List(List(Int64))")]))],
            ReaderReadsTheDtype,
            "schema entry 1 value",
            "`schema` of `scan_csv` gives `l` the dtype `List(List(Int64))`.",
        ),
        (
            vec![
                ("row_index_name", text("n")),
                ("schema", columns(&[("n", "Int64")])),
            ],
            RowIndexNameIsNoSchemaColumn,
            "row_index_name",
            "`schema` has the column `n`.",
        ),
        // Of several wrong arguments, the one that Python refuses first is named: the wrapper
        // checks `extra_columns` before the binding converts an integer, and the binding converts
        // `infer_schema_length` after `n_rows` and before `skip_rows_after_header`.
        (
            vec![
                ("n_rows", Value::Integer(-1)),
                ("extra_columns", word("ignore")),
                ("truncate_ragged_lines", flag(false)),
            ],
            IgnoredExtraColumnsAreTruncated,
            "truncate_ragged_lines",
            "Remove `truncate_ragged_lines`, or write `True`.",
        ),
        (
            vec![length(-1), ("n_rows", Value::Integer(-1))],
            RowCountIsUnsigned,
            "n_rows",
            "`n_rows` is `-1`.",
        ),
        (
            vec![("skip_rows_after_header", Value::Integer(-1)), length(-1)],
            RowCountIsUnsigned,
            "infer_schema_length",
            "`infer_schema_length` is `-1`.",
        ),
    ] {
        let refused = reader_file(&csv_reader(arguments), None).expect_err(case);
        assert_eq!(
            refused.location().to_string(),
            format!("the start, {at}"),
            "{refused}"
        );
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(rule),
            "{refused}"
        );
        assert!(refused.to_string().ends_with(case), "{refused}");
    }
}

/// The document form of a value of Python's `None` is read back as it is written.
#[test]
fn a_reader_holds_none_in_a_form_of_its_own() {
    let call = csv_reader(vec![
        ("infer_schema_length", Value::None),
        ("quote_char", Value::None),
    ]);
    let reader =
        Reader::new(StepId::new("r").expect("an identifier"), call).expect("a reader of a path");
    let document = read(&json!({ "version": 1, "steps": [head("h", 1)] }))
        .with_start(Start::Reader(reader))
        .expect("a start of a different identifier");
    let written = json_of(&document);
    let arguments = &written["start"]["reader"]["call"]["arguments"];
    assert_eq!(arguments["infer_schema_length"], json!({ "none": null }));
    assert_eq!(arguments["quote_char"], json!({ "none": null }));
    let Start::Reader(back) = read(&written).start().clone() else {
        panic!("a reader");
    };
    for parameter in ["infer_schema_length", "quote_char"] {
        assert_eq!(back.call().argument(parameter), Some(&Value::None));
    }
}

/// The rules on the bytes and lines of a CSV refuse what is wrong whatever the file holds, and
/// take the values at each side of their edges.
#[test]
fn a_csv_reader_takes_the_bytes_and_the_counts_at_the_edges_of_its_rules() {
    for taken in [
        vec![],
        vec![("separator", text(";"))],
        vec![("separator", text("\t"))],
        // A separator that is the end of a line reads each line as one column.
        vec![("separator", text("\n"))],
        vec![("eol_char", text(","))],
        vec![("eol_char", text("\r"))],
        // An empty quote turns quoting off, so it differs from nothing.
        vec![("quote_char", text(""))],
        vec![("quote_char", text("'")), ("separator", text("\""))],
        vec![("quote_char", text("")), ("separator", text("\""))],
        vec![("quote_char", text(",")), ("separator", text(";"))],
        // An `eol_char` that is the default quote, beside another quote or none.
        vec![("quote_char", text("'")), ("eol_char", text("\""))],
        vec![("quote_char", text("")), ("eol_char", text("\""))],
        vec![("comment_prefix", text("#"))],
        vec![("comment_prefix", text("//"))],
        vec![("skip_rows", Value::Integer(0))],
        vec![("skip_lines", Value::Integer(i64::MAX))],
        // Polars refuses the two together itself, with its own words.
        vec![
            ("skip_rows", Value::Integer(1)),
            ("skip_lines", Value::Integer(1)),
        ],
        vec![("skip_rows_after_header", Value::Integer(0))],
        vec![("n_rows", Value::Integer(0))],
        vec![("row_index_offset", Value::Integer(-1))],
    ] {
        let call = csv_reader(taken);
        reader_file(&call, None).unwrap_or_else(|refused| panic!("{call:?}: {refused}"));
    }
}

#[test]
fn a_csv_reader_refuses_each_byte_count_and_prefix_that_is_wrong_whatever_the_file_holds() {
    use Rule::{CommentPrefixIsNotEmpty, CsvByteIsOneByte, QuoteCharDiffers, RowCountIsUnsigned};

    for (arguments, rule, at, case) in [
        (
            vec![("separator", text(""))],
            CsvByteIsOneByte,
            "separator",
            r#"`separator` is `""`."#,
        ),
        (
            vec![("separator", text("ab"))],
            CsvByteIsOneByte,
            "separator",
            r#"`separator` is `"ab"`."#,
        ),
        // One character of two bytes in UTF-8.
        (
            vec![("separator", text("é"))],
            CsvByteIsOneByte,
            "separator",
            r#"`separator` is `"é"`."#,
        ),
        (
            vec![("quote_char", text("''"))],
            CsvByteIsOneByte,
            "quote_char",
            r#"`quote_char` is `"''"`."#,
        ),
        (
            vec![("eol_char", text(""))],
            CsvByteIsOneByte,
            "eol_char",
            r#"`eol_char` is `""`."#,
        ),
        (
            vec![("eol_char", text("\r\n"))],
            CsvByteIsOneByte,
            "eol_char",
            r#"`eol_char` is `"\r\n"`."#,
        ),
        (
            vec![("quote_char", text(","))],
            QuoteCharDiffers,
            "quote_char",
            r#"`quote_char` and `separator` are both `","`."#,
        ),
        (
            vec![("quote_char", text("\n"))],
            QuoteCharDiffers,
            "quote_char",
            r#"`quote_char` and `eol_char` are both `"\n"`."#,
        ),
        (
            vec![("quote_char", text(";")), ("separator", text(";"))],
            QuoteCharDiffers,
            "quote_char",
            r#"`quote_char` and `separator` are both `";"`."#,
        ),
        (
            vec![("quote_char", text(";")), ("eol_char", text(";"))],
            QuoteCharDiffers,
            "quote_char",
            r#"`quote_char` and `eol_char` are both `";"`."#,
        ),
        // Where the call does not write `quote_char`, the refusal is at the written byte that is
        // the default quote.
        (
            vec![("separator", text("\""))],
            QuoteCharDiffers,
            "separator",
            r#"`quote_char` and `separator` are both `"\""`."#,
        ),
        (
            vec![("eol_char", text("\""))],
            QuoteCharDiffers,
            "eol_char",
            r#"`quote_char` and `eol_char` are both `"\""`."#,
        ),
        (
            vec![("comment_prefix", text(""))],
            CommentPrefixIsNotEmpty,
            "comment_prefix",
            "Write the characters that begin a comment line, or remove `comment_prefix`.",
        ),
        (
            vec![("skip_rows", Value::Integer(-1))],
            RowCountIsUnsigned,
            "skip_rows",
            "`skip_rows` is `-1`.",
        ),
        (
            vec![("skip_lines", Value::Integer(-1))],
            RowCountIsUnsigned,
            "skip_lines",
            "`skip_lines` is `-1`.",
        ),
        (
            vec![("n_rows", Value::Integer(-1))],
            RowCountIsUnsigned,
            "n_rows",
            "`n_rows` is `-1`.",
        ),
        (
            vec![("skip_rows_after_header", Value::Integer(i64::MIN))],
            RowCountIsUnsigned,
            "skip_rows_after_header",
            "`skip_rows_after_header` is `-9223372036854775808`.",
        ),
        // Of several wrong arguments, the one that Python refuses first is named: the wrapper
        // checks the bytes of `separator` before the binding converts `skip_rows`, and the
        // binding before it reads `eol_char`.
        (
            vec![("skip_rows", Value::Integer(-1)), ("separator", text("ab"))],
            CsvByteIsOneByte,
            "separator",
            r#"`separator` is `"ab"`."#,
        ),
        (
            vec![("eol_char", text("ab")), ("skip_rows", Value::Integer(-1))],
            RowCountIsUnsigned,
            "skip_rows",
            "`skip_rows` is `-1`.",
        ),
    ] {
        let refused = reader_file(&csv_reader(arguments), None).expect_err(case);
        assert_eq!(
            refused.location().to_string(),
            format!("the start, {at}"),
            "{refused}"
        );
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(rule),
            "{refused}"
        );
        assert!(refused.to_string().ends_with(case), "{refused}");
    }
}

/// The call of the reader `entry` of a file with `arguments` beside its source.
fn call_of(entry: &'static str, arguments: Vec<(&str, Value)>) -> Call {
    let mut given = vec![NamedArgument::new(
        "source",
        Value::Path("/workspace/a.txt".to_owned()),
    )];
    given.extend(
        arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value)),
    );
    Call::from_parts(entry, given)
}

/// The rules on the counts and the offset of the readers of IPC and of lines are those of each
/// reader.
#[test]
fn a_reader_of_ipc_or_of_lines_takes_its_counts_and_its_offset_by_the_rules_of_the_readers() {
    for entry in ["polars.scan_ipc", "polars.scan_lines"] {
        for taken in [
            vec![("n_rows", Value::Integer(0))],
            vec![("n_rows", Value::Integer(i64::MAX))],
            vec![
                ("row_index_name", text("i")),
                ("row_index_offset", Value::Integer(i64::from(u32::MAX))),
            ],
            vec![("row_index_offset", Value::Integer(-1))],
        ] {
            let call = call_of(entry, taken);
            reader_file(&call, None).unwrap_or_else(|refused| panic!("{call:?}: {refused}"));
        }
        for (arguments, rule, at) in [
            (
                vec![("n_rows", Value::Integer(-1))],
                Rule::RowCountIsUnsigned,
                "the start, n_rows",
            ),
            (
                vec![
                    ("row_index_name", text("i")),
                    ("row_index_offset", Value::Integer(1 << 32)),
                ],
                Rule::RowIndexOffsetFitsTheIndex,
                "the start, row_index_offset",
            ),
        ] {
            let refused = reader_file(&call_of(entry, arguments), None).expect_err(at);
            assert_eq!(refused.location().to_string(), at, "{refused}");
            assert_eq!(refused.refusal().source(), RefusalSource::Rule(rule));
        }
    }
}

/// A rule refuses a `row_index_name` that is the name of the column of the lines, the default
/// name included, at `row_index_name`. `name` may be any other name, and the name of a row index
/// of a reader without a `name` is Polars' to judge.
#[test]
fn a_reader_of_lines_refuses_a_row_index_named_as_the_column_of_the_lines() {
    let name = |value: &str| ("name", text(value));
    let index = |value: &str| ("row_index_name", text(value));
    for taken in [
        vec![name("line")],
        vec![index("i")],
        vec![name("x"), index("line")],
        vec![name("line"), index("Line")],
        vec![name("x"), index("i")],
    ] {
        let call = call_of("polars.scan_lines", taken);
        reader_file(&call, None).unwrap_or_else(|refused| panic!("{call:?}: {refused}"));
    }
    reader_file(&call_of("polars.scan_ipc", vec![index("line")]), None)
        .expect("a reader without a column of lines");
    for (arguments, named) in [
        (vec![index("line")], "line"),
        (vec![name("x"), index("x")], "x"),
        (vec![index("y"), name("y")], "y"),
        (vec![name(""), index("")], ""),
        (vec![name("line"), index("line")], "line"),
        (vec![index("line"), ("n_rows", Value::Integer(0))], "line"),
    ] {
        let refused = reader_file(&call_of("polars.scan_lines", arguments), None)
            .expect_err("the name of the column of the lines");
        assert_eq!(refused.location().to_string(), "the start, row_index_name");
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(Rule::RowIndexNameIsNoLineColumn),
            "{refused}"
        );
        let case = format!("`row_index_name` and `name` are both `{named:?}`.");
        assert!(refused.to_string().ends_with(&case), "{refused}");
    }
}

/// The call of `polars.scan_ndjson` of a file with `arguments` beside its source.
fn ndjson_reader(arguments: Vec<(&str, Value)>) -> Call {
    call_of("polars.scan_ndjson", arguments)
}

/// The counts, the offset, the length that says how many lines give the dtypes and the columns of
/// the reader of JSON lines are taken at each edge of its rules.
#[test]
fn a_reader_of_json_lines_takes_its_counts_lengths_and_dtypes_at_the_edges_of_its_rules() {
    let length = |length| ("infer_schema_length", Value::Integer(length));
    for taken in [
        vec![length(1)],
        // Polars reserves no memory for the length of this reader, so no rule bounds it.
        vec![length(i64::MAX)],
        vec![("infer_schema_length", Value::None)],
        vec![("n_rows", Value::Integer(0))],
        vec![
            ("row_index_name", text("i")),
            ("row_index_offset", Value::Integer(i64::from(u32::MAX))),
        ],
        vec![("row_index_offset", Value::Integer(-1))],
        vec![("schema", columns(&[]))],
        vec![("schema_overrides", columns(&[]))],
        vec![("schema", columns(&[("n", "Int64")])), length(2)],
        vec![
            (
                "schema",
                columns(&[("n", "Null"), ("l", "List(List(Null))")]),
            ),
            ("row_index_name", text("i")),
        ],
        vec![(
            "schema_overrides",
            columns(&[("d", "Datetime(time_unit='us', time_zone='UTC')")]),
        )],
        vec![("ignore_errors", flag(true))],
    ] {
        let call = ndjson_reader(taken);
        reader_file(&call, None).unwrap_or_else(|refused| panic!("{call:?}: {refused}"));
    }
}

#[test]
fn a_reader_of_json_lines_refuses_what_is_wrong_whatever_the_file_holds() {
    use Rule::{
        InferSchemaLengthIsPositive, ReaderReadsTheDtype, RowCountIsUnsigned,
        RowIndexNameIsNoSchemaColumn, RowIndexOffsetFitsTheIndex, SchemaColumnsAreNamedOnce,
        SchemaOverridesStandWithoutSchema,
    };

    let length = |length| ("infer_schema_length", Value::Integer(length));
    for (arguments, rule, at, case) in [
        (
            vec![length(0)],
            InferSchemaLengthIsPositive,
            "infer_schema_length",
            "`infer_schema_length` is `0`.",
        ),
        (
            // Python refuses the length beside a `schema` too.
            vec![("schema", columns(&[("n", "Int64")])), length(0)],
            InferSchemaLengthIsPositive,
            "infer_schema_length",
            "`infer_schema_length` is `0`.",
        ),
        (
            vec![length(-1)],
            InferSchemaLengthIsPositive,
            "infer_schema_length",
            "`infer_schema_length` is `-1`.",
        ),
        (
            vec![("schema", columns(&[])), length(i64::MIN)],
            InferSchemaLengthIsPositive,
            "infer_schema_length",
            "`infer_schema_length` is `-9223372036854775808`.",
        ),
        // Python takes the length before `n_rows`: its wrapper refuses a length of 0, and its
        // binding converts the length first.
        (
            vec![("n_rows", Value::Integer(-1)), length(0)],
            InferSchemaLengthIsPositive,
            "infer_schema_length",
            "`infer_schema_length` is `0`.",
        ),
        (
            vec![("n_rows", Value::Integer(-1)), length(-1)],
            InferSchemaLengthIsPositive,
            "infer_schema_length",
            "`infer_schema_length` is `-1`.",
        ),
        (
            vec![("n_rows", Value::Integer(-1))],
            RowCountIsUnsigned,
            "n_rows",
            "`n_rows` is `-1`.",
        ),
        (
            vec![
                ("row_index_name", text("i")),
                ("row_index_offset", Value::Integer(1 << 32)),
            ],
            RowIndexOffsetFitsTheIndex,
            "row_index_offset",
            "`row_index_offset` is `4294967296`.",
        ),
        (
            vec![("schema", columns(&[("n", "Int64"), ("n", "String")]))],
            SchemaColumnsAreNamedOnce,
            "schema entry 2 key",
            "`schema` names `n` twice.",
        ),
        (
            vec![(
                "schema_overrides",
                columns(&[("s", "String"), ("s", "String")]),
            )],
            SchemaColumnsAreNamedOnce,
            "schema_overrides entry 2 key",
            "`schema_overrides` names `s` twice.",
        ),
        (
            vec![
                ("schema", columns(&[("n", "Int64")])),
                ("schema_overrides", columns(&[])),
            ],
            SchemaOverridesStandWithoutSchema,
            "schema_overrides",
            "The call gives both `schema` and `schema_overrides`.",
        ),
        (
            vec![("schema", columns(&[("n", "Int64"), ("t", "Time")]))],
            ReaderReadsTheDtype,
            "schema entry 2 value",
            "`schema` of `scan_ndjson` gives `t` the dtype `Time`.",
        ),
        (
            vec![(
                "schema_overrides",
                columns(&[("d", "Duration(time_unit='ms')")]),
            )],
            ReaderReadsTheDtype,
            "schema_overrides entry 1 value",
            "`schema_overrides` of `scan_ndjson` gives `d` the dtype `Duration(time_unit='ms')`.",
        ),
        (
            vec![("schema", columns(&[("t", "List(List(Time))")]))],
            ReaderReadsTheDtype,
            "schema entry 1 value",
            "`schema` of `scan_ndjson` gives `t` the dtype `List(List(Time))`.",
        ),
        (
            vec![
                (
                    "schema",
                    columns(&[("d", "List(Duration(time_unit='us'))")]),
                ),
                ("ignore_errors", flag(true)),
            ],
            ReaderReadsTheDtype,
            "schema entry 1 value",
            "`schema` of `scan_ndjson` gives `d` the dtype `List(Duration(time_unit='us'))`.",
        ),
        (
            vec![
                ("row_index_name", text("n")),
                ("schema", columns(&[("n", "Int64")])),
            ],
            RowIndexNameIsNoSchemaColumn,
            "row_index_name",
            "`schema` has the column `n`.",
        ),
    ] {
        let refused = reader_file(&ndjson_reader(arguments), None).expect_err(case);
        assert_eq!(
            refused.location().to_string(),
            format!("the start, {at}"),
            "{refused}"
        );
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(rule),
            "{refused}"
        );
        assert!(refused.to_string().ends_with(case), "{refused}");
    }
}

/// The statement of the rule on the dtypes of a reader advises `String` and `str.json_decode` for
/// a `List` of `Time`, and `Int64` and `cast` for a `Duration`, in a `List` too. The walk takes
/// each on a table of the columns that a reader of JSON lines gives for them: the list of times
/// read as a `String`, and the list of integers as a `List(Int64)`.
#[test]
fn the_walk_takes_what_the_dtype_rule_advises_for_a_list_of_time_and_of_duration() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let expression = |column: &str, method: Json| {
        expression_from(
            call("polars.col", json!({ "name": { "columns": [column] } })),
            vec![method],
        )
    };
    for (column, dtype, entry, given) in [
        ("t", Dtype::String, "Expr.str.json_decode", "List(Time)"),
        (
            "d",
            Dtype::List(Box::new(Dtype::Int64)),
            "Expr.cast",
            "List(Duration(time_unit='us'))",
        ),
    ] {
        let written = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": { "list": [
                expression(column, call(entry, json!({ "dtype": { "dtype": given } }))),
            ] } }),
        )]);
        let walk = Document::read(&written, TimeZonePolicy::Validate)
            .expect("a document")
            .steps()[0]
            .walk(
                0,
                &schema([(column, dtype)]),
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the in-process engine answers");
        assert!(walk.refusal().is_none(), "{given}: {:?}", walk.refusal());
        assert!(
            walk.not_known().is_none(),
            "{given}: {:?}",
            walk.not_known()
        );
    }
}
