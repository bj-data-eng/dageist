//! Writing a document gives the JSON it was read from.

use dageist_catalog::entry;
use dageist_editor::document::{Document, Step, checked_call, checked_expression};
use dageist_engine_contract::{Start, StepId, TimeZonePolicy, Value};
use serde_json::Value as Json;

use dageist_test_support::corpus::timing_steps;

/// A document in the JSON `write` gives: compact, each object's fields in the
/// order of the format, each call's arguments in the order given. It has an
/// argument of each type a parameter of the catalogue takes.
const CANONICAL: &str = concat!(
    r#"{"version":1,"steps":["#,
    r#"{"id":"columns","call":{"entry":"LazyFrame.with_columns","arguments":{"named_exprs":{"pairs":["#,
    r#"[{"columns":["x"]},{"expression":{"start":{"entry":"polars.lit","arguments":{"value":{"float":2.5},"dtype":{"dtype":"Float32"}}},"methods":[{"entry":"Expr.cum_sum","arguments":{"reverse":{"boolean":true}}}]}}],"#,
    r#"[{"columns":["y"]},{"expression":{"start":{"input":"cutoff"},"methods":[{"entry":"Expr.dt.offset_by","arguments":{"by":{"expression":{"start":{"entry":"polars.lit","arguments":{"value":{"string":"1mo"}}},"methods":[]}}}}]}}],"#,
    r#"[{"columns":["z"]},{"expression":{"start":{"entry":"polars.lit","arguments":{"value":{"integer":-7},"dtype":{"dtype":"Datetime(time_unit='ns', time_zone='UTC')"}}},"methods":[]}}]"#,
    r#"]}}}},"#,
    r#"{"id":"join","call":{"entry":"LazyFrame.join","arguments":{"other":{"table":"other"},"left_on":{"many":["#,
    r#"{"expression":{"start":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}]},"#,
    r#""how":{"choice":"left"},"coalesce":{"boolean":null},"suffix":{"string":"_r"},"force_parallel":{"boolean":false}}}},"#,
    r#"{"id":"condition","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"many":[{"expression":{"start":{"entry":"polars.when","arguments":{"predicates":{"many":["#,
    r#"{"expression":{"start":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}]}}},"methods":["#,
    r#"{"entry":"When.then","arguments":{"statement":{"expression":{"start":{"entry":"polars.lit","arguments":{"value":{"string":"y"}}},"methods":[]}}}},"#,
    r#"{"entry":"Then.otherwise","arguments":{"statement":{"expression":{"start":{"entry":"polars.lit","arguments":{"value":{"string":"n"}}},"methods":[]}}}}]}}]}}}}"#,
    r#"]}"#,
);

#[test]
fn a_document_in_the_written_form_is_written_back_exactly() {
    let document = Document::read(CANONICAL, TimeZonePolicy::Validate).expect("a document");
    assert_eq!(document.steps().len(), 3);
    assert_eq!(document.write(), CANONICAL);
}

#[test]
fn what_is_written_reads_back_as_the_same_document() {
    let document = Document::read(CANONICAL, TimeZonePolicy::Validate).expect("a document");
    let again =
        Document::read(&document.write(), TimeZonePolicy::Validate).expect("the text just written");
    assert_eq!(again, document);
    assert_eq!(again.write(), document.write());
}

#[test]
fn json_in_another_field_order_is_written_as_the_same_json() {
    let shuffled = r#"{"steps":[{"call":{"arguments":{"exprs":{"many":[]}},"entry":"LazyFrame.select"},"id":"a"}],"version":1}"#;
    let document = Document::read(shuffled, TimeZonePolicy::Validate).expect("a document");
    let (written, original): (Json, Json) = (
        serde_json::from_str(&document.write()).expect("JSON"),
        serde_json::from_str(shuffled).expect("JSON"),
    );
    assert_eq!(written, original);
}

#[test]
fn the_storyboards_steps_are_written_as_the_same_json() {
    let text = timing_steps();
    let written = Document::read(text, TimeZonePolicy::Validate)
        .expect("a document")
        .write();
    let (written, original): (Json, Json) = (
        serde_json::from_str(&written).expect("JSON"),
        serde_json::from_str(text).expect("JSON"),
    );
    assert_eq!(written, original);
}

#[test]
fn a_document_made_in_code_is_written_in_the_format() {
    let call = |id: &str, arguments: Vec<(&str, Value)>| {
        checked_call(entry(id).expect("an entry"), arguments).expect("a call")
    };
    let field = Value::Expression(
        checked_expression(
            Start::Call(call(
                "polars.col",
                vec![("name", Value::Columns(vec!["document_id".into()]))],
            )),
            vec![],
        )
        .expect("an expression"),
    );
    let sort = Step::new(
        StepId::new("by_key").expect("an id"),
        call("LazyFrame.sort", vec![("by", Value::Many(vec![field]))]),
    )
    .expect("a step");
    let document = Document::new(vec![sort]).expect("a document");
    let expected = concat!(
        r#"{"version":1,"steps":[{"id":"by_key","call":{"entry":"LazyFrame.sort","arguments":{"#,
        r#""by":{"many":[{"expression":{"start":{"entry":"polars.col","arguments":{"#,
        r#""name":{"columns":["document_id"]}}},"methods":[]}}]}}}}]}"#,
    );
    assert_eq!(document.write(), expected);
    assert_eq!(
        Document::read(expected, TimeZonePolicy::Validate).expect("a document"),
        document
    );
}

#[test]
fn a_float_that_needs_all_seventeen_digits_reads_back_exactly() {
    // 0.07 * 3.0 is the f64 0.21000000000000002, which is not the f64 0.21.
    let exact = 0.07_f64 * 3.0;
    assert_ne!(exact, 0.21);
    let text = CANONICAL.replacen("2.5", &format!("{exact:?}"), 1);
    assert!(text.contains("0.21000000000000002"));
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    assert_eq!(document.write(), text);
    assert_eq!(
        Document::read(&document.write(), TimeZonePolicy::Validate).expect("the text just written"),
        document
    );
}

#[test]
fn a_pattern_is_written_and_read_as_a_type_of_its_own_and_one_that_is_no_regular_expression_is_read()
 {
    let step = |pattern: &str| {
        format!(
            concat!(
                r#"{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"many":["#,
                r#"{{"expression":{{"start":{{"entry":"polars.col","arguments":{{"name":{{"columns":["owner"]}}}}}},"methods":["#,
                r#"{{"entry":"Expr.str.contains","arguments":{{"pattern":{pattern}}}}}]}}}}]}}}}}}}}]}}"#,
            ),
            pattern = pattern
        )
    };
    // A pattern is a string, written as it is entered, and a half-entered one is a document still:
    // the step is refused where it is built, with the reason, not where it is read.
    for typed in [r#""\\d+""#, r#""(Comp""#] {
        let text = step(&format!(r#"{{"pattern":{typed}}}"#));
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        assert_eq!(document.write(), text);
    }
    // A pattern is no string: an argument of the one type is refused where the other is taken.
    let as_a_string = step(r#"{"string":"a"}"#);
    assert!(Document::read(&as_a_string, TimeZonePolicy::Validate).is_err());
    let not_a_string = step(r#"{"pattern":1}"#);
    assert!(Document::read(&not_a_string, TimeZonePolicy::Validate).is_err());
}

#[test]
fn a_document_is_written_indented_for_a_file_and_reads_back_the_same() {
    let compact = r#"{"version":1,"steps":[{"id":"top","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"many":[{"expression":{"start":{"entry":"polars.element","arguments":{}},"methods":[]}}]}}}}]}"#;
    let document = Document::read(compact, TimeZonePolicy::Validate).expect("a document");
    let indented = document.write_indented();
    assert_eq!(
        indented,
        concat!(
            "{\n",
            "  \"version\": 1,\n",
            "  \"steps\": [\n",
            "    {\n",
            "      \"id\": \"top\",\n",
            "      \"call\": {\n",
            "        \"entry\": \"LazyFrame.select\",\n",
            "        \"arguments\": {\n",
            "          \"exprs\": {\n",
            "            \"many\": [\n",
            "              {\n",
            "                \"expression\": {\n",
            "                  \"start\": {\n",
            "                    \"entry\": \"polars.element\",\n",
            "                    \"arguments\": {}\n",
            "                  },\n",
            "                  \"methods\": []\n",
            "                }\n",
            "              }\n",
            "            ]\n",
            "          }\n",
            "        }\n",
            "      }\n",
            "    }\n",
            "  ]\n",
            "}\n",
        )
    );
    let again = Document::read(&indented, TimeZonePolicy::Validate).expect("the indented text");
    assert_eq!(again, document);
    assert_eq!(again.write_indented(), indented);
    // The document with every type of argument reads back the same from its indented JSON.
    let every = Document::read(CANONICAL, TimeZonePolicy::Validate).expect("a document");
    let read = Document::read(&every.write_indented(), TimeZonePolicy::Validate)
        .expect("the indented text");
    assert_eq!(read, every);
    assert_eq!(read.write(), CANONICAL);
}
