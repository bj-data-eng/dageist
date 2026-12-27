//! The writer of a query: what a document reads and writes of it, where a malformed one is
//! refused, that each edit of the steps keeps it, and which file a writer writes.

use std::path::Path;

use dageist_editor::catalog::StepFrame;
use dageist_editor::document::{
    Cause, Document, DocumentRefusal, EditProblem, ReadError, Reader, Start, Thing, Writer,
    writer_file,
};
use dageist_engine_contract::{
    Call, Dtype, Field, Location, NamedArgument, RefusalSource, Rule, Schema, Segment, StepId,
    TimeZonePolicy, Value,
};
use serde_json::{Value as Json, json};

use crate::support::step;

fn read(text: &Json) -> Document {
    Document::read(&text.to_string(), TimeZonePolicy::Validate).expect("a document")
}

fn refused(text: &Json) -> DocumentRefusal {
    match Document::read(&text.to_string(), TimeZonePolicy::Validate) {
        Err(ReadError::Refused(refusal)) => refusal,
        other => panic!("not refused: {other:?} for {text}"),
    }
}

fn head(id: &str, n: i64) -> Json {
    step(id, "LazyFrame.head", json!({ "n": { "integer": n } }))
}

/// The writer of the file at `path`, under the identifier `id`.
fn writer(id: &str, path: &str) -> Json {
    json!({ "id": id, "call": {
        "entry": "LazyFrame.sink_parquet",
        "arguments": { "path": { "path": path } },
    } })
}

/// The document of `steps` that ends in a writer of `data/out.parquet` called `id`.
fn to_writer(id: &str, steps: Vec<Json>) -> Json {
    json!({ "version": 1, "steps": steps, "writer": writer(id, "data/out.parquet") })
}

fn json_of(document: &Document) -> Json {
    serde_json::from_str(&document.write()).expect("JSON")
}

#[test]
fn a_document_with_a_writer_reads_back_as_the_same_document() {
    let text = to_writer("sink_parquet", vec![head("h", 1)]);
    let document = read(&text);
    let written_by = document.writer().expect("a writer");
    assert_eq!(written_by.id().as_str(), "sink_parquet");
    assert_eq!(written_by.call().entry_id(), "LazyFrame.sink_parquet");
    assert_eq!(
        written_by.call().argument("path"),
        Some(&Value::Path("data/out.parquet".to_owned()))
    );
    assert_eq!(json_of(&document), text);
    // The writer is written after the steps.
    assert!(
        document.write().starts_with(r#"{"version":1,"steps":["#)
            && document
                .write()
                .contains(r#"],"writer":{"id":"sink_parquet","#),
        "{}",
        document.write()
    );
    assert_eq!(
        &Document::read(&document.write_indented(), TimeZonePolicy::Validate).expect("a document"),
        &document
    );
    // Admission does not judge the text of the path, so a path that a rule refuses still opens.
    let refused_path = json!({ "version": 1, "steps": [], "writer": writer("w", "../a.parquet") });
    assert_eq!(json_of(&read(&refused_path)), refused_path);
    // Without the writer the document is that of the steps alone.
    let without = read(&json!({ "version": 1, "steps": [head("h", 1)] }));
    assert_ne!(document, without);
    assert_eq!(document.without_writer(), without);
    assert_eq!(without.writer(), None);
    assert_eq!(
        without
            .with_writer(document.writer().cloned())
            .expect("an identifier of its own"),
        document
    );
}

#[test]
fn a_writer_that_the_catalogue_refuses_is_refused_at_the_writer() {
    let at_the_writer = Location::of_writer();
    let at_lazy = Location::of_writer().then(Segment::Parameter("lazy".to_owned()));
    let at_level = Location::of_writer().then(Segment::Parameter("compression_level".to_owned()));
    let call = |entry: &str, arguments: Json| json!({ "id": "w", "call": { "entry": entry, "arguments": arguments } });
    for (writer, location) in [
        (json!(null), &at_the_writer),
        (json!({}), &at_the_writer),
        (json!({ "id": "", "call": {} }), &at_the_writer),
        (json!({ "id": "w" }), &at_the_writer),
        // A step entry is no writer, and a reader entry neither.
        (call("LazyFrame.head", json!({})), &at_the_writer),
        (call("polars.scan_parquet", json!({})), &at_the_writer),
        (call("LazyFrame.sink_delta", json!({})), &at_the_writer),
        (
            call(
                "LazyFrame.sink_parquet",
                json!({ "lazy": { "boolean": true } }),
            ),
            &at_lazy,
        ),
        (
            call(
                "LazyFrame.sink_parquet",
                json!({ "compression_level": { "string": "1" } }),
            ),
            &at_level,
        ),
    ] {
        let text = json!({ "version": 1, "steps": [], "writer": writer });
        let refusal = refused(&text);
        assert_eq!(refusal.location(), location, "{text}: {refusal}");
        assert!(refusal.location().is_of_writer(), "{text}");
    }
    // A writer is no step and no start.
    let call = json!({
        "entry": "LazyFrame.sink_parquet",
        "arguments": { "path": { "path": "a.parquet" } },
    });
    for text in [
        json!({ "version": 1, "steps": [{ "id": "s", "call": call }] }),
        json!({ "version": 1, "start": { "reader": { "id": "r", "call": call } }, "steps": [] }),
    ] {
        assert!(
            matches!(refused(&text).cause(), Cause::WrongPosition { .. }),
            "{text}"
        );
    }
}

#[test]
fn the_identifier_of_the_writer_is_no_step_s_and_no_reader_s() {
    for text in [
        to_writer("h", vec![head("h", 1)]),
        json!({
            "version": 1,
            "start": { "reader": { "id": "r", "call": {
                "entry": "polars.scan_parquet",
                "arguments": { "source": { "path": "a.parquet" } },
            } } },
            "steps": [],
            "writer": writer("r", "b.parquet"),
        }),
    ] {
        let refusal = refused(&text);
        assert!(
            matches!(refusal.cause(), Cause::DuplicateStep(_)),
            "{refusal}"
        );
        assert_eq!(refusal.location(), &Location::of_writer(), "{refusal}");
    }

    // A new step skips the identifier of the writer.
    let document = read(&to_writer("head", vec![]));
    let frame = StepFrame {
        schema: None,
        columns: &[],
        tables: &[],
    };
    let added = document
        .add_step(0, "LazyFrame.head", &frame)
        .expect("a head");
    assert_eq!(added.steps()[0].id().as_str(), "head_2");
    assert_eq!(added.writer(), document.writer());
    // A writer whose identifier a step has is refused where it is added.
    let steps = read(&json!({ "version": 1, "steps": [head("head", 1)] }));
    let refusal = steps
        .with_writer(document.writer().cloned())
        .expect_err("a step has the identifier");
    assert!(matches!(refusal.cause(), Cause::DuplicateStep(_)));

    // A reader whose identifier the writer has is refused where the start is set.
    let call = Call::from_parts(
        "polars.scan_parquet",
        vec![NamedArgument::new(
            "source",
            Value::Path("a.parquet".to_owned()),
        )],
    );
    let id = document.writer().expect("a writer").id().clone();
    let reader = Reader::new(id, call).expect("a reader of a path");
    let refusal = document
        .with_start(Start::Reader(reader))
        .expect_err("the writer has the identifier");
    assert!(
        matches!(refusal.cause(), Cause::DuplicateStep(_)),
        "{refusal}"
    );
    assert_eq!(refusal.location(), &Location::of_writer(), "{refusal}");
}

#[test]
fn each_edit_of_the_steps_keeps_the_writer() {
    let document = read(&to_writer("w", vec![head("h", 1), head("i", 2)]));
    let first = Location::of_step(0, Some(document.steps()[0].id().clone()));
    let second = Location::of_step(1, Some(document.steps()[1].id().clone()));
    let frame = StepFrame {
        schema: None,
        columns: &[],
        tables: &[],
    };
    let count = first.clone().then(Segment::Parameter("n".to_owned()));
    for (name, edit) in [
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
    ] {
        let edit = edit.unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_ne!(edit, document, "{name}");
        assert_eq!(edit.writer(), document.writer(), "{name}");
        assert_eq!(read(&json_of(&edit)), edit, "{name}");
    }
    // A change of the start keeps it too.
    let empty = document.with_start(Start::Empty).expect("an empty table");
    assert_eq!(empty.writer(), document.writer());
}

#[test]
fn a_location_at_the_writer_names_no_step_to_edit() {
    let document = read(&to_writer("w", vec![head("h", 1)]));
    for location in [
        Location::of_writer(),
        Location::of_writer().then(Segment::Parameter("path".to_owned())),
    ] {
        let error = document
            .set_argument(&location, Value::Path("b.parquet".to_owned()))
            .expect_err("the writer is no step");
        assert!(
            matches!(
                error.problem(),
                EditProblem::NoStep { steps: 1 } | EditProblem::WrongLocation { .. }
            ),
            "{error}"
        );
    }
    assert_eq!(Thing::of_segment(&Segment::Writer), Thing::Writer);
    assert_eq!(Thing::Writer.to_string(), "the writer of the query");
}

/// A list of steps adds no writer, and a step is swapped for none.
#[test]
fn no_edit_adds_a_writer_as_a_step() {
    let document = read(&to_writer("w", vec![head("h", 1)]));
    let frame = StepFrame {
        schema: None,
        columns: &[],
        tables: &[],
    };
    let first = Location::of_step(0, Some(document.steps()[0].id().clone()));
    for edit in [
        document.add_step(1, "LazyFrame.sink_parquet", &frame),
        document.swap_step(&first, "LazyFrame.sink_parquet", &frame),
    ] {
        let error = edit.expect_err("a writer is no step");
        assert!(
            matches!(
                error.problem(),
                EditProblem::NotAStep { entry } if *entry == "LazyFrame.sink_parquet"
            ),
            "{error}"
        );
    }
}

#[test]
fn a_writer_is_made_of_a_writer_entry_alone() {
    let call = |entry: &'static str| {
        Call::from_parts(
            entry,
            vec![NamedArgument::new(
                "path",
                Value::Path("a.parquet".to_owned()),
            )],
        )
    };
    let id = || StepId::new("w").expect("an identifier");
    Writer::new(id(), call("LazyFrame.sink_parquet")).expect("a writer");
    for entry in ["polars.scan_parquet", "LazyFrame.head", "polars.col"] {
        assert!(Writer::new(id(), call(entry)).is_err(), "{entry}");
    }
}

/// The call of `sink_parquet` of `path` with `arguments` beside it.
fn parquet_writer(path: &str, arguments: Vec<(&str, Value)>) -> Call {
    let mut given = vec![NamedArgument::new("path", Value::Path(path.to_owned()))];
    given.extend(
        arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value)),
    );
    Call::from_parts("LazyFrame.sink_parquet", given)
}

#[test]
fn a_writer_writes_the_file_of_its_path_inside_the_folder_of_the_workspace() {
    let folder = Path::new("/workspace");
    let file = |path: &str, folder| writer_file(&parquet_writer(path, vec![]), None, folder);
    assert_eq!(
        file("data/a.parquet", Some(folder)).expect("a file"),
        Path::new("/workspace/data/a.parquet")
    );
    assert_eq!(
        file("/elsewhere/a.parquet", None).expect("a file"),
        Path::new("/elsewhere/a.parquet")
    );
    for (path, folder, rule) in [
        ("", Some(folder), Rule::PathIsNotEmpty),
        ("s3://bucket/a.parquet", Some(folder), Rule::PathIsNotAUrl),
        (
            "~/a.parquet",
            Some(folder),
            Rule::PathDoesNotBeginWithATilde,
        ),
        ("data/../a.parquet", Some(folder), Rule::PathHasNoParentPart),
        ("./a.parquet", Some(folder), Rule::RelativePathHasPlainParts),
        ("data/a.parquet", None, Rule::RelativePathNeedsAWorkspace),
    ] {
        let refusal = file(path, folder).expect_err(path);
        assert_eq!(refusal.location().to_string(), "the writer, path");
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(rule),
            "{path:?}: {refusal}"
        );
    }
    let missing = writer_file(
        &Call::from_parts("LazyFrame.sink_parquet", vec![]),
        None,
        Some(folder),
    )
    .expect_err("no path");
    assert_eq!(missing.refusal().source(), RefusalSource::Structure);
    assert_eq!(
        missing.to_string(),
        "the writer, path: Required parameter `path` is not set"
    );
}

/// A rule refuses a value of an argument that Python refuses or writes as another, and takes the
/// values at each side of its edges. Admission of a document takes each of them.
#[test]
fn a_writer_refuses_each_argument_that_is_wrong_whatever_the_table_holds() {
    let word = |word: &str| ("compression", Value::Choice(word.to_owned()));
    let level = |level| ("compression_level", Value::Integer(level));
    let rows = |size| ("row_group_size", Value::Integer(size));
    let page = |size| ("data_page_size", Value::Integer(size));
    let metadata = |keys: &[&str]| {
        (
            "metadata",
            Value::Pairs(
                keys.iter()
                    .map(|key| {
                        (
                            Value::String((*key).to_owned()),
                            Value::String("v".to_owned()),
                        )
                    })
                    .collect(),
            ),
        )
    };
    let file = |arguments: Vec<(&str, Value)>| {
        writer_file(&parquet_writer("/a.parquet", arguments), None, None)
    };

    for taken in [
        vec![level(1)],
        vec![level(22)],
        vec![word("zstd"), level(1)],
        vec![word("gzip"), level(0)],
        vec![word("gzip"), level(9)],
        vec![word("brotli"), level(0)],
        vec![word("brotli"), level(11)],
        // A word that takes no level does not read it.
        vec![word("lz4"), level(i64::from(i32::MAX))],
        vec![word("snappy"), level(i64::from(i32::MIN))],
        vec![word("uncompressed"), level(100)],
        vec![rows(0)],
        vec![rows(i64::from(u32::MAX))],
        vec![page(0)],
        vec![page(i64::MAX)],
        vec![metadata(&[])],
        vec![metadata(&["arrow:schema", "ARROW:schemas", ""])],
    ] {
        file(taken.clone()).unwrap_or_else(|refused| panic!("{taken:?}: {refused}"));
    }

    let level_rule = Rule::CompressionLevelFitsTheCompression;
    for (arguments, rule, at, case) in [
        (
            vec![level(0)],
            level_rule,
            "the writer, compression_level",
            "`compression_level` is `0`, with `compression` `\"zstd\"`.",
        ),
        (
            vec![level(23)],
            level_rule,
            "the writer, compression_level",
            "`compression_level` is `23`, with `compression` `\"zstd\"`.",
        ),
        (
            vec![word("gzip"), level(10)],
            level_rule,
            "the writer, compression_level",
            "`compression_level` is `10`, with `compression` `\"gzip\"`.",
        ),
        (
            vec![word("gzip"), level(256)],
            level_rule,
            "the writer, compression_level",
            "`compression_level` is `256`, with `compression` `\"gzip\"`.",
        ),
        (
            vec![word("gzip"), level(-1)],
            level_rule,
            "the writer, compression_level",
            "`compression_level` is `-1`, with `compression` `\"gzip\"`.",
        ),
        (
            vec![word("brotli"), level(-1)],
            level_rule,
            "the writer, compression_level",
            "`compression_level` is `-1`, with `compression` `\"brotli\"`.",
        ),
        (
            vec![word("brotli"), level(12)],
            level_rule,
            "the writer, compression_level",
            "`compression_level` is `12`, with `compression` `\"brotli\"`.",
        ),
        (
            vec![word("lz4"), level(1 << 31)],
            level_rule,
            "the writer, compression_level",
            "`compression_level` is `2147483648`, with `compression` `\"lz4\"`.",
        ),
        (
            vec![rows(-1)],
            Rule::SizeInRowsFitsTheIndex,
            "the writer, row_group_size",
            "`row_group_size` is `-1`.",
        ),
        (
            vec![rows(1 << 32)],
            Rule::SizeInRowsFitsTheIndex,
            "the writer, row_group_size",
            "`row_group_size` is `4294967296`.",
        ),
        (
            vec![page(-1)],
            Rule::DataPageSizeIsUnsigned,
            "the writer, data_page_size",
            "`data_page_size` is `-1`.",
        ),
        (
            vec![metadata(&["a", "b", "a"])],
            Rule::MetadataKeysAreNamedOnce,
            "the writer, metadata entry 3 key",
            "The key is `a`.",
        ),
        (
            vec![metadata(&["a", "ARROW:schema"])],
            Rule::MetadataKeepsArrowSchema,
            "the writer, metadata entry 2 key",
            "The key is `ARROW:schema`.",
        ),
    ] {
        let refused = file(arguments).expect_err(case);
        assert_eq!(refused.location().to_string(), at, "{refused}");
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(rule),
            "{refused}"
        );
        assert!(refused.to_string().ends_with(case), "{refused}");
    }
}

/// The rules on the table are judged where the steps give one, at the writer.
#[test]
fn a_writer_refuses_a_table_that_it_cannot_write() {
    let call = parquet_writer("/a.parquet", vec![]);
    let table = |dtype: Dtype| {
        Schema::try_from_columns(vec![Field::new("n", Dtype::Int64), Field::new("s", dtype)])
            .expect("two columns")
    };
    let empty = Dtype::Struct(Vec::new());
    writer_file(&call, None, None).expect("no table to judge");
    writer_file(&call, Some(&table(Dtype::Int64)), None).expect("a table that is written");
    let refused = writer_file(&call, Some(&table(Dtype::List(Box::new(empty)))), None)
        .expect_err("a struct of no field");
    assert_eq!(refused.location(), &Location::of_writer());
    assert_eq!(
        refused.refusal().source(),
        RefusalSource::Rule(Rule::ParquetStructHasAField)
    );
    assert!(
        refused
            .to_string()
            .starts_with("the writer: A table written to Parquet")
            && refused
                .to_string()
                .ends_with("The column `s` is `List(Struct())`."),
        "{refused}"
    );
}

/// The call of `sink_csv` of `path` with `arguments` beside it.
fn csv_writer(path: &str, arguments: Vec<(&str, Value)>) -> Call {
    let mut given = vec![NamedArgument::new("path", Value::Path(path.to_owned()))];
    given.extend(
        arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value)),
    );
    Call::from_parts("LazyFrame.sink_csv", given)
}

fn string(parameter: &'static str, value: &str) -> (&'static str, Value) {
    (parameter, Value::String(value.to_owned()))
}

fn word(parameter: &'static str, value: &str) -> (&'static str, Value) {
    (parameter, Value::Choice(value.to_owned()))
}

fn flag(parameter: &'static str, value: bool) -> (&'static str, Value) {
    (parameter, Value::Boolean(Some(value)))
}

fn integer(parameter: &'static str, value: i64) -> (&'static str, Value) {
    (parameter, Value::Integer(value))
}

/// The ending of the path is judged against `compression` where `check_extension` is not `False`,
/// as Polars judges a path that it opens: `.gz` or none for `gzip`, `.zst` or none for `zstd`, and
/// none of the three for `uncompressed`. A file name that begins with a dot has no ending.
#[test]
fn a_csv_writer_judges_the_ending_of_its_path_against_its_compression() {
    let file = |path: &str, arguments| writer_file(&csv_writer(path, arguments), None, None);
    for (path, compression) in [
        ("/a.csv", None),
        ("/a", None),
        ("/a.GZ", None),
        ("/.gz", None),
        ("/a.gz.", None),
        ("/a.csv.gz", Some("gzip")),
        ("/a", Some("gzip")),
        ("/a.zst", Some("zstd")),
        ("/a", Some("zstd")),
    ] {
        let arguments = compression
            .map(|word_| vec![word("compression", word_)])
            .unwrap_or_default();
        file(path, arguments).unwrap_or_else(|refused| panic!("{path}: {refused}"));
    }
    for (path, compression) in [
        ("/a.gz", "uncompressed"),
        ("/a.zst", "uncompressed"),
        ("/a.zstd", "uncompressed"),
        ("/a.csv", "gzip"),
        ("/a.GZ", "gzip"),
        ("/a.", "gzip"),
        ("/a.zstd", "zstd"),
        ("/a.csv.gz", "zstd"),
    ] {
        let refused = file(path, vec![word("compression", compression)]).expect_err("the ending");
        assert_eq!(refused.location().to_string(), "the writer, path");
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(Rule::ExtensionFitsTheCompression),
            "{refused}"
        );
        assert!(
            refused.to_string().ends_with(&format!(
                "The path is `{path}`, with `compression` `\"{compression}\"`."
            )),
            "{refused}"
        );
        file(
            path,
            vec![
                word("compression", compression),
                flag("check_extension", false),
            ],
        )
        .expect("an ending that is not checked");
    }
    // Without `compression`, the ending is judged as of `uncompressed`, the default.
    let refused = file("/a.gz", vec![]).expect_err("the ending");
    assert_eq!(
        refused.refusal().source(),
        RefusalSource::Rule(Rule::ExtensionFitsTheCompression),
        "{refused}"
    );
    // A `check_extension` of `None` is no Boolean, which the builder refuses, not this rule.
    file("/a.gz", vec![("check_extension", Value::Boolean(None))])
        .expect("an ending that no rule judges");
}

/// The rules of the arguments of `sink_csv` but that of the ending of its path, with values at each
/// side of their edges.
#[test]
fn a_csv_writer_refuses_each_argument_that_is_wrong_whatever_the_table_holds() {
    let file = |arguments| writer_file(&csv_writer("/a", arguments), None, None);
    for taken in [
        vec![word("compression", "gzip"), integer("compression_level", 0)],
        vec![word("compression", "gzip"), integer("compression_level", 9)],
        vec![
            word("compression", "zstd"),
            integer("compression_level", i64::from(u32::MAX)),
        ],
        vec![integer("compression_level", i64::from(u32::MAX))],
        vec![integer("float_precision", 0)],
        vec![integer("float_precision", 65_535)],
        vec![string("separator", ";")],
        vec![string("separator", "\t")],
        vec![string("separator", " ")],
        vec![string("separator", ":")],
        vec![string("quote_char", "'")],
        vec![string("separator", "\""), string("quote_char", "'")],
        vec![string("line_terminator", "\r\n")],
        vec![string("line_terminator", "|\n")],
        vec![string("line_terminator", "x\n")],
        vec![string("separator", ";"), string("line_terminator", ",")],
        vec![string("separator", ";"), string("line_terminator", "1,")],
        // Beside `decimal_comma` a `separator` of `,` stays, and a line end or another
        // character ends a row apart from the values.
        vec![flag("decimal_comma", true), string("separator", ",")],
        vec![
            flag("decimal_comma", true),
            string("separator", ";"),
            string("line_terminator", ",\n"),
        ],
        vec![flag("decimal_comma", true), string("line_terminator", "|")],
        vec![
            flag("decimal_comma", false),
            string("separator", ";"),
            string("quote_char", ","),
        ],
        vec![string("null_value", "")],
        vec![string("null_value", "NA")],
        vec![string("null_value", "a,b"), word("quote_style", "always")],
        vec![string("null_value", "a\nb"), word("quote_style", "always")],
        vec![string("date_format", "%Y%m%d")],
        vec![string("date_format", "%d/%m/%Y")],
        vec![string("datetime_format", "%F %T")],
        vec![
            string("time_format", "%H,%M"),
            word("quote_style", "always"),
        ],
        vec![
            string("time_format", "%H,%M"),
            word("quote_style", "non_numeric"),
        ],
        vec![string("date_format", "%n"), word("quote_style", "always")],
        vec![string("separator", "%"), string("date_format", "%Y%m%d")],
        vec![flag("decimal_comma", true)],
        vec![flag("float_scientific", true)],
        vec![flag("decimal_comma", true), flag("float_scientific", false)],
        vec![
            flag("decimal_comma", true),
            flag("float_scientific", true),
            integer("float_precision", 2),
        ],
    ] {
        file(taken.clone()).unwrap_or_else(|refused| panic!("{taken:?}: {refused}"));
    }

    let level = Rule::ExternalCompressionLevelFitsTheCompression;
    let apart = Rule::CsvByteStandsApartFromValues;
    let terminator = Rule::LineTerminatorEndsARow;
    let null = Rule::NullValueNeedsNoQuotes;
    let format = Rule::TemporalFormatNeedsNoQuotes;
    let mut refused = vec![
        (
            vec![
                word("compression", "gzip"),
                integer("compression_level", 10),
            ],
            level,
            "compression_level",
        ),
        (
            vec![
                word("compression", "gzip"),
                integer("compression_level", i64::from(u32::MAX)),
            ],
            level,
            "compression_level",
        ),
        (
            vec![
                word("compression", "zstd"),
                integer("compression_level", -1),
            ],
            level,
            "compression_level",
        ),
        (
            vec![integer("compression_level", 1 << 32)],
            level,
            "compression_level",
        ),
        (
            vec![integer("float_precision", -1)],
            Rule::FloatPrecisionFits,
            "float_precision",
        ),
        (
            vec![integer("float_precision", 65_536)],
            Rule::FloatPrecisionFits,
            "float_precision",
        ),
        (
            vec![string("separator", "ab")],
            Rule::CsvWriterByteIsOneByte,
            "separator",
        ),
        (
            vec![string("separator", "")],
            Rule::CsvWriterByteIsOneByte,
            "separator",
        ),
        (
            vec![string("quote_char", "")],
            Rule::CsvWriterByteIsOneByte,
            "quote_char",
        ),
        (
            vec![string("quote_char", "é")],
            Rule::CsvWriterByteIsOneByte,
            "quote_char",
        ),
        (
            vec![string("separator", "\"")],
            Rule::CsvWriterQuoteCharDiffers,
            "separator",
        ),
        (
            vec![string("quote_char", ",")],
            Rule::CsvWriterQuoteCharDiffers,
            "quote_char",
        ),
        // `,` is written by a numeric value beside `decimal_comma`.
        (
            vec![
                flag("decimal_comma", true),
                string("separator", ";"),
                string("quote_char", ","),
            ],
            apart,
            "quote_char",
        ),
        (
            vec![flag("decimal_comma", true), string("line_terminator", ",")],
            terminator,
            "line_terminator",
        ),
        (
            vec![
                flag("decimal_comma", true),
                string("separator", ";"),
                string("line_terminator", "1,"),
            ],
            terminator,
            "line_terminator",
        ),
        // A `line_terminator` of characters that values are written with.
        (
            vec![string("line_terminator", "x")],
            terminator,
            "line_terminator",
        ),
        (
            vec![string("line_terminator", "END")],
            terminator,
            "line_terminator",
        ),
        (
            vec![string("line_terminator", "1+-.")],
            terminator,
            "line_terminator",
        ),
        (
            vec![string("line_terminator", "")],
            terminator,
            "line_terminator",
        ),
        (
            vec![string("line_terminator", ",\n")],
            terminator,
            "line_terminator",
        ),
        (
            vec![string("line_terminator", "\"")],
            terminator,
            "line_terminator",
        ),
        (
            vec![string("separator", ";"), string("line_terminator", ";")],
            terminator,
            "line_terminator",
        ),
        (vec![string("null_value", "\"")], null, "null_value"),
        (
            vec![string("null_value", "\""), word("quote_style", "always")],
            null,
            "null_value",
        ),
        (vec![string("null_value", "a,b")], null, "null_value"),
        (vec![string("null_value", "\r")], null, "null_value"),
        (
            vec![string("null_value", "\n"), word("quote_style", "never")],
            null,
            "null_value",
        ),
        (
            vec![
                string("null_value", ","),
                word("quote_style", "non_numeric"),
            ],
            null,
            "null_value",
        ),
        (
            vec![string("line_terminator", ";"), string("null_value", "a;b")],
            null,
            "null_value",
        ),
        (vec![string("date_format", "%Y\"")], format, "date_format"),
        (
            vec![string("date_format", "%Y\""), word("quote_style", "always")],
            format,
            "date_format",
        ),
        (vec![string("date_format", "%Y,%m")], format, "date_format"),
        (vec![string("time_format", "%n")], format, "time_format"),
        (
            vec![
                string("separator", "\t"),
                string("datetime_format", "%F%t%T"),
            ],
            format,
            "datetime_format",
        ),
        (
            vec![string("separator", ":"), string("time_format", "%T")],
            format,
            "time_format",
        ),
        (
            vec![string("separator", "/"), string("date_format", "%D")],
            format,
            "date_format",
        ),
        (
            vec![
                string("datetime_format", "%Y\n"),
                word("quote_style", "never"),
            ],
            format,
            "datetime_format",
        ),
        (
            vec![flag("decimal_comma", true), flag("float_scientific", true)],
            Rule::ScientificDecimalCommaNeedsAPrecision,
            "float_scientific",
        ),
    ];
    // A separator or a quote character that numeric values, dates, Booleans or the ends of lines
    // write.
    for character in ["1", "a", "Z", "+", "-", ".", "\n", "\r"] {
        refused.push((vec![string("separator", character)], apart, "separator"));
        refused.push((vec![string("quote_char", character)], apart, "quote_char"));
    }
    for (arguments, rule, parameter) in refused {
        let case = format!("{arguments:?}");
        let refusal = file(arguments).expect_err(&case);
        assert_eq!(
            refusal.location().to_string(),
            format!("the writer, {parameter}"),
            "{case}"
        );
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(rule),
            "{case}: {refusal}"
        );
    }
}

/// A CSV file holds no table of zero columns, and no nested value, with rows or none.
#[test]
fn a_csv_writer_refuses_a_table_that_it_cannot_write() {
    let call = csv_writer("/a.csv", vec![]);
    let table = |columns: Vec<Field>| Schema::try_from_columns(columns).expect("columns");
    let none = writer_file(&call, Some(&table(Vec::new())), None).expect_err("no column");
    assert_eq!(none.location(), &Location::of_writer());
    assert_eq!(
        none.refusal().source(),
        RefusalSource::Rule(Rule::CsvTableHasAColumn)
    );
    assert!(
        none.to_string().ends_with("The table has zero columns."),
        "{none}"
    );
    let list = Field::new("l", Dtype::List(Box::new(Dtype::Int64)));
    let refused = writer_file(
        &call,
        Some(&table(vec![Field::new("n", Dtype::Int64), list])),
        None,
    )
    .expect_err("a list");
    assert_eq!(
        refused.refusal().source(),
        RefusalSource::Rule(Rule::CsvColumnDtypeIsWritten)
    );
    assert!(
        refused
            .to_string()
            .ends_with("The column `l` is `List(Int64)`."),
        "{refused}"
    );
}

/// The call of the writer `entry` of `path` with `arguments` beside it.
fn call_of(entry: &'static str, path: &str, arguments: Vec<(&str, Value)>) -> Call {
    let mut given = vec![NamedArgument::new("path", Value::Path(path.to_owned()))];
    given.extend(
        arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value)),
    );
    Call::from_parts(entry, given)
}

/// `record_batch_size` is `0 <= n <= 2^32 - 1`, as `row_group_size` is, and `sink_ipc` takes any
/// ending of a path.
#[test]
fn an_ipc_writer_refuses_a_record_batch_size_past_the_row_index() {
    let file = |path: &str, arguments| {
        writer_file(&call_of("LazyFrame.sink_ipc", path, arguments), None, None)
    };
    for taken in [
        vec![integer("record_batch_size", 0)],
        vec![integer("record_batch_size", 1)],
        vec![integer("record_batch_size", i64::from(u32::MAX))],
        vec![word("compression", "lz4")],
    ] {
        file("/a.gz", taken.clone()).unwrap_or_else(|refused| panic!("{taken:?}: {refused}"));
    }
    for size in [-1, 1 << 32, i64::MAX] {
        let refused = file("/a.arrow", vec![integer("record_batch_size", size)]).expect_err("size");
        assert_eq!(
            refused.location().to_string(),
            "the writer, record_batch_size"
        );
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(Rule::SizeInRowsFitsTheIndex),
            "{refused}"
        );
        assert!(
            refused
                .to_string()
                .ends_with(&format!("`record_batch_size` is `{size}`.")),
            "{refused}"
        );
    }
}

/// `sink_ndjson` judges the ending of its path and the level of its codec as `sink_csv` does.
#[test]
fn a_json_lines_writer_judges_the_ending_of_its_path_and_the_level_of_its_codec() {
    let file = |path: &str, arguments| {
        writer_file(
            &call_of("LazyFrame.sink_ndjson", path, arguments),
            None,
            None,
        )
    };
    for (path, arguments) in [
        ("/a.ndjson", vec![]),
        ("/a.ndjson.gz", vec![word("compression", "gzip")]),
        ("/a.zst", vec![word("compression", "zstd")]),
        ("/a.gz", vec![flag("check_extension", false)]),
        (
            "/a",
            vec![word("compression", "gzip"), integer("compression_level", 9)],
        ),
        (
            "/a",
            vec![
                word("compression", "zstd"),
                integer("compression_level", i64::from(u32::MAX)),
            ],
        ),
        ("/a", vec![integer("compression_level", 10)]),
    ] {
        file(path, arguments.clone())
            .unwrap_or_else(|refused| panic!("{path} {arguments:?}: {refused}"));
    }
    let extension = Rule::ExtensionFitsTheCompression;
    let level = Rule::ExternalCompressionLevelFitsTheCompression;
    for (path, arguments, rule, at, case) in [
        (
            "/a.ndjson",
            vec![word("compression", "gzip")],
            extension,
            "the writer, path",
            "The path is `/a.ndjson`, with `compression` `\"gzip\"`.",
        ),
        (
            "/a.zst",
            vec![],
            extension,
            "the writer, path",
            "The path is `/a.zst`, with `compression` `\"uncompressed\"`.",
        ),
        (
            "/a",
            vec![
                word("compression", "gzip"),
                integer("compression_level", 10),
            ],
            level,
            "the writer, compression_level",
            "`compression_level` is `10`, with `compression` `\"gzip\"`.",
        ),
        (
            "/a",
            vec![integer("compression_level", -1)],
            level,
            "the writer, compression_level",
            "`compression_level` is `-1`, with `compression` `\"uncompressed\"`.",
        ),
        (
            "/a",
            vec![
                word("compression", "zstd"),
                integer("compression_level", 1 << 32),
            ],
            level,
            "the writer, compression_level",
            "`compression_level` is `4294967296`, with `compression` `\"zstd\"`.",
        ),
        // The ending answers before the level.
        (
            "/a.gz",
            vec![integer("compression_level", -1)],
            extension,
            "the writer, path",
            "The path is `/a.gz`, with `compression` `\"uncompressed\"`.",
        ),
    ] {
        let refused = file(path, arguments).expect_err(case);
        assert_eq!(refused.location().to_string(), at, "{refused}");
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(rule),
            "{refused}"
        );
        assert!(refused.to_string().ends_with(case), "{refused}");
    }
}

/// A file of JSON lines holds no `Binary`, at any depth, and no `Map` or extension dtype, whose
/// inner dtypes are not seen; an IPC file takes each of them.
#[test]
fn a_json_lines_writer_refuses_a_table_that_holds_binary() {
    let unnamed = |name: &str| Dtype::Unclassified {
        name: name.to_owned(),
        display: name.to_owned(),
    };
    let table = |dtype: Dtype| {
        Schema::try_from_columns(vec![Field::new("n", Dtype::Int64), Field::new("b", dtype)])
            .expect("two columns")
    };
    let writer = |entry: &'static str| call_of(entry, "/a", vec![]);
    for (dtype, named) in [
        (unnamed("Binary"), "`Binary`."),
        (Dtype::List(Box::new(unnamed("Binary"))), "`List(Binary)`."),
        (
            Dtype::Struct(vec![Field::new("x", unnamed("Binary"))]),
            "`.",
        ),
        (Dtype::Array(Box::new(unnamed("Map")), 1), "`."),
        (unnamed("Extension"), "`."),
    ] {
        let refused = writer_file(
            &writer("LazyFrame.sink_ndjson"),
            Some(&table(dtype.clone())),
            None,
        )
        .expect_err("binary");
        assert_eq!(refused.location(), &Location::of_writer());
        assert_eq!(
            refused.refusal().source(),
            RefusalSource::Rule(Rule::JsonLinesHoldNoBinary),
            "{refused}"
        );
        assert!(
            refused
                .to_string()
                .starts_with("the writer: A table written by `sink_ndjson`")
                && refused.to_string().contains("The column `b` is `")
                && refused.to_string().ends_with(named),
            "{refused}"
        );
        writer_file(&writer("LazyFrame.sink_ipc"), Some(&table(dtype)), None)
            .expect("an IPC file takes it");
    }
    for dtype in [
        Dtype::Int64,
        unnamed("Categorical"),
        Dtype::List(Box::new(unnamed("Enum"))),
        Dtype::Struct(Vec::new()),
        Dtype::Array(Box::new(Dtype::Int64), 0),
    ] {
        writer_file(&writer("LazyFrame.sink_ndjson"), Some(&table(dtype)), None)
            .expect("a table that is written");
    }
    writer_file(
        &writer("LazyFrame.sink_ndjson"),
        Some(&Schema::try_from_columns(Vec::new()).expect("no column")),
        None,
    )
    .expect("a table of no column is written");
}
