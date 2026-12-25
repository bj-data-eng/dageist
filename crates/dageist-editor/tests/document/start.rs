//! The start of a query: what a document reads and writes of it, where a malformed one is
//! refused, that each edit of the steps keeps it, and which file a reader reads.

use std::path::Path;

use dageist_editor::catalog::StepFrame;
use dageist_editor::document::{Cause, Document, DocumentRefusal, ReadError, Start, reader_file};
use dageist_engine_contract::{
    Call, Location, NamedArgument, RefusalSource, Rule, Segment, TimeZonePolicy, Value,
};
use serde_json::{Value as Json, json};

use crate::support::step;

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
    let at_n_rows = Location::of_start().then(Segment::Parameter("n_rows".to_owned()));
    let call = |entry: &str, arguments: Json| json!({ "reader": { "id": "r", "call": { "entry": entry, "arguments": arguments } } });
    for (start, location) in [
        (json!({ "reader": {} }), &at_the_start),
        (json!({ "reader": { "id": "", "call": {} } }), &at_the_start),
        // A step entry is no reader, and a reader of no entry of the catalogue neither.
        (call("LazyFrame.head", json!({})), &at_the_start),
        (call("polars.scan_csv", json!({})), &at_the_start),
        (
            call("polars.scan_parquet", json!({ "n_rows": { "integer": 1 } })),
            &at_n_rows,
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
            json!({ "n_rows": { "integer": 1 } })
        ))
        .to_string(),
        "the start, n_rows: `n_rows` stays at its default: dageist does not offer it yet. Remove \
         the argument"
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
