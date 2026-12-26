//! A transform whose query ends in a writer: its table goes on to the nodes after it, a writer
//! that a rule refuses is a problem of the node, and nothing is written.

use std::path::Path;

use dageist::{Problem, Session};
use dageist_engine_contract::{Location, RefusalSource, Rule, Segment};
use dageist_graph::NodeId;

use super::start::{corpus_folder, transform};
use super::{columns, problems, set_steps, source};

/// The writer of `path`.
fn writer(path: &str) -> String {
    format!(
        r#""writer":{{"id":"sink_parquet","call":{{"entry":"LazyFrame.sink_parquet",
        "arguments":{{"path":{{"path":{}}}}}}}}}"#,
        serde_json::Value::from(path)
    )
}

/// A step that extracts the groups of a pattern of no group from `customer`, which gives a
/// `Struct` of no field.
const NO_FIELD: &str = r#"{"id":"groups","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[
  {"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["customer"]}}},
  "methods":[{"entry":"Expr.str.extract_groups","arguments":{"pattern":{"pattern":"a"}}}]}}]}}}}"#;

/// The query of `steps` that ends in the writer of `path`.
fn to(path: &str, steps: &str) -> String {
    format!(r#"{{"version":1,"steps":[{steps}],{}}}"#, writer(path))
}

/// A source of the orders, a transform whose query is `document` after it and a transform after
/// that one.
fn orders_through(session: &mut Session, document: &str) -> (NodeId, NodeId) {
    let orders = source(session, "Orders", "orders.csv");
    let made = transform(session, Some(&orders));
    let after = transform(session, Some(&made));
    set_steps(session, &made, document);
    (made, after)
}

/// The refusals of the writer that the node `node` reports, at their locations, and nothing
/// else.
fn refusals(session: &Session, node: &NodeId) -> Vec<(Location, RefusalSource)> {
    problems(session, node)
        .into_iter()
        .map(|problem| match problem {
            Problem::WriterRefused(refusal) => {
                (refusal.location().clone(), refusal.refusal().source())
            }
            other => panic!("another problem: {other}"),
        })
        .collect()
}

#[test]
fn a_query_that_ends_in_a_writer_gives_its_table_to_the_nodes_after_it_and_writes_no_file() {
    let folder = std::env::temp_dir().join(format!("dageist-writer-{}", NodeId::mint()));
    std::fs::create_dir(&folder).expect("a folder of the test");
    let written = folder.join("orders.parquet");
    let mut session = Session::new(1).in_folder(folder.clone());
    let (made, after) = orders_through(&mut session, &to("orders.parquet", ""));
    for node in [&made, &after] {
        assert_eq!(problems(&session, node), []);
        assert_eq!(
            columns(&session, node),
            ["order_id: Int64", "customer: String", "amount: Int64"]
        );
    }
    let exists = written.exists();
    std::fs::remove_dir_all(&folder).expect("the folder is removed");
    assert!(!exists, "working the graph out writes no file");
}

#[test]
fn a_writer_that_a_rule_refuses_is_a_problem_of_the_node_which_still_gives_its_table() {
    let path = Path::new(&corpus_folder()).join("out.parquet");
    let absolute = path.to_str().expect("a UTF-8 path");
    let at_path = Location::of_writer().then(Segment::Parameter("path".to_owned()));
    for (document, location, rule) in [
        (
            to("../out.parquet", ""),
            at_path.clone(),
            Rule::PathHasNoParentPart,
        ),
        // A session of no workspace has no folder for a relative path.
        (
            to("out.parquet", ""),
            at_path,
            Rule::RelativePathNeedsAWorkspace,
        ),
        // The rules on the table are judged on that of the last step.
        (
            to(absolute, NO_FIELD),
            Location::of_writer(),
            Rule::ParquetStructHasAField,
        ),
    ] {
        let mut session = Session::new(1);
        let (made, after) = orders_through(&mut session, &document);
        assert_eq!(
            refusals(&session, &made),
            [(location, RefusalSource::Rule(rule))],
            "{document}"
        );
        assert!(!columns(&session, &made).is_empty(), "{document}");
        assert_eq!(problems(&session, &after), [], "{document}");
        assert!(!path.exists(), "{document}");
    }
}

#[test]
fn a_writer_after_a_step_that_is_refused_is_judged_by_its_arguments_alone() {
    let step = r#"{"id":"missing","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[
      {"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["absent"]}}},
      "methods":[]}}]}}}}"#;
    let mut session = Session::new(1);
    let (made, _) = orders_through(&mut session, &to("../out.parquet", step));
    let problems = problems(&session, &made);
    assert!(
        matches!(
            problems.as_slice(),
            [Problem::StepsStopped, Problem::WriterRefused(refusal)]
                if refusal.refusal().source() == RefusalSource::Rule(Rule::PathHasNoParentPart)
        ),
        "{problems:?}"
    );
}
