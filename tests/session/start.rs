//! A transform whose query starts from an empty table or from a reader of a file: it needs no
//! connected table, gives its rows to the nodes after it, and is refused where a table is
//! connected to it. A path that a rule refuses is a problem of the node, and the engine is not
//! asked to read it.

use std::path::{Path, PathBuf};

use dageist::{Problem, Session};
use dageist_engine_contract::{
    EngineContext, FrameColumns, Previews, RefusalSource, RequestContext, Rule,
};
use dageist_graph::{Edit, Gap, Kind, NodeId, Reference, Slot};

use super::{
    InsideTheDocument, columns, corpus, edit, engine, problems, set_steps, source, working_rows,
};

/// A query that starts empty and selects two integers, as `n`.
const FROM_EMPTY: &str = r#"{"version":1,"start":{"empty":{}},"steps":[
  {"id":"rows","call":{"entry":"LazyFrame.select","arguments":{"named_exprs":{"pairs":[[{"columns":["n"]},
    {"expression":{"root":{"entry":"polars.int_range","arguments":{
      "start":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1}}},"methods":[]}},
      "end":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":3}}},"methods":[]}}
    }},"methods":[]}}]]}}}}
]}"#;

pub(super) fn transform(session: &mut Session, follows: Option<&NodeId>) -> NodeId {
    edit(
        session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: follows.cloned(),
            name: None,
        },
    )
    .expect("a transform")
}

#[test]
fn a_query_that_starts_empty_needs_no_table_and_gives_its_rows_to_the_nodes_after_it() {
    let mut session = Session::new(1);
    let made = transform(&mut session, None);
    assert_eq!(
        problems(&session, &made),
        [Problem::Gap(Gap::Unconnected(Slot::Table))]
    );
    set_steps(&mut session, &made, FROM_EMPTY);
    let after = transform(&mut session, Some(&made));
    let output = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Output,
            follows: Some(after.clone()),
            name: None,
        },
    )
    .expect("an output");
    for node in [&made, &after] {
        assert_eq!(problems(&session, node), []);
        assert_eq!(columns(&session, node), ["n: Int64"]);
    }
    assert_eq!(columns(&session, &output), ["n: Int64"]);

    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (workings, _) = session
        .work_out_cached(
            EngineContext::new(engine(), &request),
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    let worked = workings.node(&made).expect("the transform");
    let bindings = worked.bindings.as_ref().expect("what its steps run on");
    assert_eq!(bindings.table_name, None);
    assert_eq!(
        engine()
            .columns(&request, &bindings.table)
            .expect("the columns of the empty table"),
        []
    );
    let report = worked.report.as_ref().expect("a report");
    assert_eq!(report.source().columns(), []);
    let rows = working_rows(
        &workings
            .node(&after)
            .expect("the next")
            .bindings
            .as_ref()
            .expect("bound")
            .table,
    );
    assert_eq!(
        engine()
            .working_rows_native(&rows)
            .expect("rows of this engine")
            .height(),
        2
    );
}

#[test]
fn a_table_connected_beside_an_empty_start_is_refused_at_the_start() {
    let mut session = Session::new(1);
    let orders = source(&mut session, "Orders", "orders.csv");
    let made = transform(&mut session, Some(&orders));
    let after = transform(&mut session, Some(&made));
    set_steps(&mut session, &made, FROM_EMPTY);
    assert_eq!(problems(&session, &made), [Problem::TableBesideStart]);
    assert_eq!(
        Problem::TableBesideStart.to_string(),
        "the start: the query gives its table at its start, so it takes no connected table. \
         Disconnect the table"
    );
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (workings, _) = session
        .work_out_cached(
            EngineContext::new(engine(), &request),
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    let worked = workings.node(&made).expect("the transform");
    assert!(worked.bindings.is_none());
    assert!(worked.columns.is_none());
    assert_eq!(
        problems(&session, &after),
        [Problem::NoTableGiven {
            slot: Slot::Table,
            from: made.clone(),
        }]
    );

    edit(
        &mut session,
        Edit::Disconnect {
            node: made.clone(),
            slot: Slot::Table,
        },
    );
    assert_eq!(problems(&session, &made), []);
    assert_eq!(columns(&session, &after), ["n: Int64"]);
}

/// The folder of the workspace whose relative paths name the files of the corpus.
pub(super) fn corpus_folder() -> PathBuf {
    Path::new(&corpus(""))
        .canonicalize()
        .expect("the corpus folder")
}

/// A query that starts from a reader of `path` and has `steps`.
fn from_reader(path: &str, steps: &str) -> String {
    format!(
        r#"{{"version":1,"start":{{"reader":{{"id":"scan_parquet","call":{{
          "entry":"polars.scan_parquet","arguments":{{"source":{{"path":{}}}}}}}}}}},"steps":[{steps}]}}"#,
        serde_json::Value::from(path)
    )
}

const HEAD_TWO: &str =
    r#"{"id":"head","call":{"entry":"LazyFrame.head","arguments":{"n":{"integer":2}}}}"#;

/// The strings of the first rows of the table that the transform `node` gives.
fn shown(session: &Session, node: &NodeId) -> Vec<Vec<Option<String>>> {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (workings, _) = session
        .work_out_cached(
            EngineContext::new(engine(), &request),
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    let report = workings
        .node(node)
        .expect("the node")
        .report
        .as_ref()
        .expect("a report");
    let rows = working_rows(&report.output().expect("the table of the steps"));
    engine()
        .render_preview(&request, &rows)
        .expect("the preview")
        .rows()
        .to_vec()
}

#[test]
fn a_query_that_starts_from_a_reader_reads_its_file_and_gives_its_rows_to_the_nodes_after_it() {
    let mut session = Session::new(1).in_folder(corpus_folder());
    let made = transform(&mut session, None);
    // The path is relative to the folder of the workspace.
    set_steps(
        &mut session,
        &made,
        &from_reader("orders.parquet", HEAD_TWO),
    );
    let after = transform(&mut session, Some(&made));
    for node in [&made, &after] {
        assert_eq!(problems(&session, node), []);
        assert_eq!(
            columns(&session, node),
            ["order_id: Int64", "customer: String", "amount: Int64"]
        );
    }
    // The first two rows of `orders.csv`, which `orders.parquet` holds.
    let cells = |row: [&str; 3]| row.map(|cell| Some(cell.to_owned())).to_vec();
    assert_eq!(
        shown(&session, &made),
        [cells(["1", "ada", "120"]), cells(["2", "bo", "35"])]
    );

    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (workings, _) = session
        .work_out_cached(
            EngineContext::new(engine(), &request),
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    let worked = workings.node(&made).expect("the transform");
    let bindings = worked.bindings.as_ref().expect("what its steps run on");
    assert_eq!(bindings.table_name, None);
    assert_eq!(
        engine()
            .columns(&request, &bindings.table)
            .expect("the columns of the reader")
            .len(),
        3
    );

    // An absolute path needs no folder.
    let mut without = Session::new(1);
    let made = transform(&mut without, None);
    let absolute = corpus_folder().join("orders.parquet");
    set_steps(
        &mut without,
        &made,
        &from_reader(absolute.to_str().expect("a UTF-8 path"), ""),
    );
    assert_eq!(problems(&without, &made), []);
}

#[test]
fn a_path_that_a_rule_refuses_is_a_problem_of_the_node_and_the_engine_is_not_asked() {
    let absolute = corpus_folder().join("orders.parquet");
    let inside = absolute.to_str().expect("a UTF-8 path");
    let climbing = format!("{}/../corpus/orders.parquet", corpus_folder().display());
    let url = format!("file:{inside}");
    let cases = [
        ("", Rule::PathIsNotEmpty),
        ("s3://bucket/orders.parquet", Rule::PathIsNotAUrl),
        (url.as_str(), Rule::PathIsNotAUrl),
        ("~/orders.parquet", Rule::PathDoesNotBeginWithATilde),
        ("../corpus/orders.parquet", Rule::PathHasNoParentPart),
        (climbing.as_str(), Rule::PathHasNoParentPart),
        ("./orders.parquet", Rule::RelativePathHasPlainParts),
        ("orders.parquet/", Rule::RelativePathHasPlainParts),
    ];
    // A relative path of a session of no workspace.
    let folderless = [("orders.parquet", Rule::RelativePathNeedsAWorkspace)];
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    for (folder, cases) in [(Some(corpus_folder()), &cases[..]), (None, &folderless[..])] {
        for &(path, rule) in cases {
            let mut session = Session::new(1);
            if let Some(folder) = folder.clone() {
                session = session.in_folder(folder);
            }
            let made = transform(&mut session, None);
            let after = transform(&mut session, Some(&made));
            set_steps(&mut session, &made, &from_reader(path, HEAD_TWO));
            let recording = InsideTheDocument::default();
            let (workings, _) = session
                .work_out_cached(
                    EngineContext::new(&recording, &request),
                    &dageist::WorkedCache::default(),
                )
                .expect("the local graph engine answers");
            assert_eq!(recording.files_read(), 0, "{path:?}");
            assert_eq!(recording.documents_entered(), 0, "{path:?}");
            let worked = workings.node(&made).expect("the transform");
            let [Problem::StartRefused(refused)] = worked.problems.as_slice() else {
                panic!("{path:?}: {:?}", worked.problems);
            };
            assert_eq!(
                refused.refusal().source(),
                RefusalSource::Rule(rule),
                "{path:?}"
            );
            assert_eq!(refused.location().to_string(), "the start, source");
            assert!(worked.bindings.is_none() && worked.columns.is_none());
            assert_eq!(
                workings.node(&after).expect("the next").problems,
                [Problem::NoTableGiven {
                    slot: Slot::Table,
                    from: made.clone(),
                }]
            );
        }
    }
    let mut session = Session::new(1);
    let made = transform(&mut session, None);
    set_steps(&mut session, &made, &from_reader("../a.parquet", ""));
    let [problem] = <[Problem; 1]>::try_from(problems(&session, &made)).expect("one problem");
    assert_eq!(
        problem.to_string(),
        "the start, source: A path must have no `..` part. Write the path of the file without it. \
         The path is `../a.parquet`."
    );
}

#[test]
fn an_argument_of_a_reader_that_a_rule_refuses_is_a_problem_of_the_node_and_the_file_is_not_read() {
    let mut session = Session::new(1).in_folder(corpus_folder());
    let made = transform(&mut session, None);
    set_steps(
        &mut session,
        &made,
        &from_reader("orders.parquet", "")
            .replace(r#""source""#, r#""n_rows":{"integer":-1},"source""#),
    );
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let recording = InsideTheDocument::default();
    let (workings, _) = session
        .work_out_cached(
            EngineContext::new(&recording, &request),
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    assert_eq!(recording.files_read(), 0);
    let worked = workings.node(&made).expect("the transform");
    let [Problem::StartRefused(refused)] = worked.problems.as_slice() else {
        panic!("{:?}", worked.problems);
    };
    assert_eq!(
        refused.refusal().source(),
        RefusalSource::Rule(Rule::RowCountIsUnsigned)
    );
    assert_eq!(refused.location().to_string(), "the start, n_rows");
    assert!(worked.bindings.is_none() && worked.columns.is_none());
}

#[test]
fn a_table_connected_beside_a_reader_start_is_refused_and_the_file_is_not_read() {
    let mut session = Session::new(1).in_folder(corpus_folder());
    let orders = source(&mut session, "Orders", "orders.csv");
    let made = transform(&mut session, Some(&orders));
    set_steps(&mut session, &made, &from_reader("orders.parquet", ""));
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let recording = InsideTheDocument::default();
    let (workings, _) = session
        .work_out_cached(
            EngineContext::new(&recording, &request),
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    assert_eq!(recording.files_read(), 0);
    let worked = workings.node(&made).expect("the transform");
    assert_eq!(worked.problems, [Problem::TableBesideStart]);
    assert!(worked.bindings.is_none() && worked.columns.is_none());
}

#[test]
fn a_file_that_a_reader_cannot_read_is_a_problem_of_the_node_that_names_it() {
    let folder = corpus_folder();
    for path in ["missing.parquet", "orders.csv", "."] {
        let text = folder.join(path);
        let mut session = Session::new(1);
        let made = transform(&mut session, None);
        set_steps(
            &mut session,
            &made,
            &from_reader(text.to_str().expect("a UTF-8 path"), ""),
        );
        let [Problem::FileUnreadable(words)] =
            <[Problem; 1]>::try_from(problems(&session, &made)).expect("one problem")
        else {
            panic!("{path}");
        };
        assert!(
            words.contains(&format!("`{}`", text.display())),
            "{path}: {words}"
        );
    }
}

/// A query that starts from a reader of `orders.parquet` whose `schema` gives `order_id` as
/// `String`, which the file holds as `Int64`, and has `steps`. Its columns are given, and no row
/// of it is read.
fn of_another_dtype(steps: &str) -> String {
    let schema = r#""schema":{"pairs":[
      [{"columns":["order_id"]},{"dtype":"String"}],
      [{"columns":["customer"]},{"dtype":"String"}],
      [{"columns":["amount"]},{"dtype":"Int64"}]]}"#;
    from_reader("orders.parquet", steps).replace(r#""source""#, &format!(r#"{schema},"source""#))
}

/// Why a node cannot read the column `order_id` that it connects from a transform whose query is
/// `query`.
fn unreadable_column(query: &str) -> String {
    let mut session = Session::new(1).in_folder(corpus_folder());
    let made = transform(&mut session, None);
    set_steps(&mut session, &made, query);
    assert_eq!(problems(&session, &made), []);
    let reading = transform(&mut session, None);
    edit(
        &mut session,
        Edit::ConnectNew {
            node: reading.clone(),
            from: Reference::Column {
                node: made,
                column: "order_id".to_owned(),
            },
        },
    );
    problems(&session, &reading)
        .into_iter()
        .find_map(|problem| match problem {
            Problem::InputUnreadable { reason, .. } => Some(reason),
            _ => None,
        })
        .expect("the column cannot be read")
}

#[test]
fn a_column_connected_from_a_reader_names_the_file_in_its_error() {
    let reason = unreadable_column(&of_another_dtype(""));
    let file = corpus_folder().join("orders.parquet");
    let named = format!("reading the column: `{}`: ", file.display());
    assert!(reason.starts_with(&named), "{reason}");
}

#[test]
fn a_column_connected_from_a_step_after_a_reader_names_no_file() {
    let reason = unreadable_column(&of_another_dtype(HEAD_TWO));
    assert!(reason.starts_with("reading the column: "), "{reason}");
    assert!(!reason.contains("orders.parquet"), "{reason}");
}
