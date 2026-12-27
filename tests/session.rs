//! The session works a graph out through the engine: tests on the small files
//! in `tests/corpus`, each shaped for the case it tests.

use dageist_engine_contract::{FrameRows, InputReads};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use dageist::{Problem, Session, Stale};
use dageist_editor::document::Document;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Call, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    DocumentRuns, EngineContext, FileFormat, Frame as EngineFrame, FrameCaching, FrameColumns,
    FrameScans, InputDescription, InputError, Inputs, OperationResult, Preview, Previews,
    RequestContext, Scalar, StepId, TimeZonePolicy, WorkingRows,
};
use dageist_graph::{
    CanvasPosition, Edit, File, Format, Gap, InputKind, Kind, Name, NodeBounds, NodeId, Parameter,
    ParameterName, Reference, Slot,
};
use dageist_polars::InProcessEngine;

dageist_polars::declare_polars_allocator!();

#[cfg(any(unix, windows))]
#[path = "session/worked_cache.rs"]
mod worked_cache;

#[path = "session/engine_stop.rs"]
mod engine_stop;

#[path = "session/start.rs"]
mod start;

#[path = "session/writer.rs"]
mod writer;

fn engine() -> &'static InProcessEngine {
    static ENGINE: OnceLock<InProcessEngine> = OnceLock::new();
    ENGINE.get_or_init(InProcessEngine::new)
}

/// The native engine, which notes whether it is running a transform's document and how often it
/// was asked to. It implements the capabilities of the graph's walk and no more.
#[derive(Default)]
struct InsideTheDocument {
    inside: AtomicBool,
    entered: AtomicUsize,
    reads: AtomicUsize,
}

impl InsideTheDocument {
    fn is_inside(&self) -> bool {
        self.inside.load(Ordering::SeqCst)
    }

    fn documents_entered(&self) -> usize {
        self.entered.load(Ordering::SeqCst)
    }

    /// How often the engine was asked to read a file by a reader.
    fn files_read(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl FrameCaching for InsideTheDocument {}

impl FrameScans for InsideTheDocument {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<EngineFrame> {
        engine().scan(request, path, format)
    }

    fn read_file(
        &self,
        request: &RequestContext,
        reader: &Call,
        file: &Path,
    ) -> OperationResult<EngineFrame> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        engine().read_file(request, reader, file)
    }

    fn empty_frame(&self, request: &RequestContext) -> OperationResult<EngineFrame> {
        engine().empty_frame(request)
    }
}

impl FrameColumns for InsideTheDocument {
    fn columns(
        &self,
        request: &RequestContext,
        frame: &EngineFrame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        engine().columns(request, frame)
    }
}

impl FrameRows for InsideTheDocument {
    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &EngineFrame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        engine().working_rows(request, frame, rows, stop)
    }
}

impl DocumentRuns for InsideTheDocument {
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        self.entered.fetch_add(1, Ordering::SeqCst);
        self.inside.store(true, Ordering::SeqCst);
        let result = engine().execute_document(request, inputs, mode, steps, gate);
        self.inside.store(false, Ordering::SeqCst);
        result
    }
}

impl Previews for InsideTheDocument {
    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        engine().render_preview(request, rows)
    }
}

impl InputReads for InsideTheDocument {
    fn read_column(
        &self,
        request: &RequestContext,
        frame: &EngineFrame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        engine().read_column(request, frame, column)
    }

    fn parse_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        string: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        engine().parse_parameter(request, dtype, string)
    }

    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        engine().describe_inputs(request, inputs)
    }
}

fn working_rows(frame: &EngineFrame) -> WorkingRows {
    engine()
        .working_rows(
            &RequestContext::within(std::time::Duration::from_secs(60)),
            frame,
            10,
            &|| false,
        )
        .expect("the selected engine reads rows")
        .expect("the read completes")
}

fn same_rows(left: &WorkingRows, right: &WorkingRows) -> bool {
    let left = engine().working_rows_native(left).unwrap();
    let right = engine().working_rows_native(right).unwrap();
    left.equals_missing(right)
}

fn corpus(name: &str) -> String {
    format!("{}/tests/corpus/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Makes `edit` on the graph at its current revision and gives the node it
/// added, if any.
fn edit(session: &mut Session, edit: Edit) -> Option<NodeId> {
    let revision = session.graph_revision();
    session.edit_graph(revision, &edit).unwrap().unwrap()
}

/// Adds a source reading the CSV file `file` of the corpus, named `name`.
fn source(session: &mut Session, name: &str, file: &str) -> NodeId {
    let node = edit(
        session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Source,
            follows: None,
            name: None,
        },
    )
    .unwrap();
    edit(
        session,
        Edit::Rename {
            node: node.clone(),
            name: Name::new(name).unwrap(),
        },
    );
    edit(
        session,
        Edit::SetFile {
            node: node.clone(),
            file: Some(File {
                path: corpus(file),
                format: Format::Csv,
            }),
        },
    );
    node
}

/// The columns `node` gives, as `name: dtype`.
fn columns(session: &Session, node: &NodeId) -> Vec<String> {
    session
        .work_out_cached(
            dageist_engine_contract::EngineContext::new(
                engine(),
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
            &dageist::WorkedCache::default(),
        )
        .map(|(workings, _)| workings)
        .expect("the local graph engine answers")
        .node(node)
        .unwrap()
        .columns
        .as_ref()
        .unwrap()
        .iter()
        .map(|column| format!("{}: {}", column.name(), column.dtype()))
        .collect()
}

fn problems(session: &Session, node: &NodeId) -> Vec<Problem> {
    session
        .work_out_cached(
            dageist_engine_contract::EngineContext::new(
                engine(),
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
            &dageist::WorkedCache::default(),
        )
        .map(|(workings, _)| workings)
        .expect("the local graph engine answers")
        .node(node)
        .unwrap()
        .problems
        .clone()
}

/// Sets the steps of the transform `node` to the document `json`.
fn set_steps(session: &mut Session, node: &NodeId, json: &str) {
    let document = Document::read(json, TimeZonePolicy::Validate).unwrap();
    let revision = session.document(node).unwrap().1;
    session
        .edit_document(node, revision, |_| Ok::<_, ()>(document))
        .unwrap()
        .unwrap();
}

#[test]
fn a_source_gives_the_columns_of_its_file() {
    let mut session = Session::new(1);
    let orders = source(&mut session, "Orders", "orders.csv");
    assert_eq!(
        columns(&session, &orders),
        ["order_id: Int64", "customer: String", "amount: Int64"]
    );
    assert_eq!(problems(&session, &orders), []);
}

#[test]
fn a_graph_walk_can_stop_between_steps_of_a_transform() {
    let mut session = Session::new(1);
    let orders = source(&mut session, "Orders", "orders.csv");
    let transform = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: Some(orders),
            name: None,
        },
    )
    .unwrap();
    set_steps(
        &mut session,
        &transform,
        r#"{"version":1,"steps":[
            {"id":"first","call":{"entry":"LazyFrame.head","arguments":{}}},
            {"id":"second","call":{"entry":"LazyFrame.head","arguments":{}}},
            {"id":"third","call":{"entry":"LazyFrame.head","arguments":{}}},
            {"id":"fourth","call":{"entry":"LazyFrame.head","arguments":{}}}
        ]}"#,
    );
    let nodes: Vec<NodeId> = session.graph().order().into_iter().cloned().collect();
    let request = RequestContext::within(std::time::Duration::from_secs(60));

    // An uninterrupted walk shows where the transform's document is: each observation of `stop`
    // is noted with whether the engine is running the document at that moment.
    let watching = InsideTheDocument::default();
    let observations = RefCell::new(Vec::new());
    let (full, _stage) = session
        .work_out_targets_cached_until(
            EngineContext::new(&watching, &request),
            &nodes,
            &|| {
                observations.borrow_mut().push(watching.is_inside());
                false
            },
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers")
        .unwrap();
    let observations = observations.into_inner();
    let inside: Vec<usize> = observations
        .iter()
        .enumerate()
        .filter_map(|(index, inside)| inside.then_some(index))
        .collect();
    assert!(
        inside.len() >= 2,
        "the walk observes stop between the steps of the document: {observations:?}"
    );
    assert_eq!(watching.documents_entered(), 1);
    let report = full.node(&transform).unwrap().report.as_ref().unwrap();
    assert_eq!(report.steps().len(), 4);
    assert!(report.output().is_some());

    // Asking to stop at the second observation inside the document ends the walk there, in the
    // document and not at a boundary of the graph.
    let stopping_at = inside[1];
    let watching = InsideTheDocument::default();
    let seen = Cell::new(0);
    let stopped_inside = Cell::new(None);
    let stopped = session
        .work_out_targets_cached_until(
            EngineContext::new(&watching, &request),
            &nodes,
            &|| {
                let index = seen.get();
                seen.set(index + 1);
                let stop = index == stopping_at;
                if stop {
                    stopped_inside.set(Some(watching.is_inside()));
                }
                stop
            },
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    assert!(stopped.is_none());
    assert_eq!(watching.documents_entered(), 1, "the engine was reached");
    assert_eq!(
        stopped_inside.get(),
        Some(true),
        "the stop was seen in the document"
    );
    assert_eq!(seen.get(), stopping_at + 1, "the walk ended at the stop");
}

#[test]
fn a_source_without_a_file_or_with_one_that_cannot_be_read_says_so() {
    let mut session = Session::new(1);
    let empty = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Source,
            follows: None,
            name: None,
        },
    )
    .unwrap();
    assert_eq!(problems(&session, &empty), [Problem::Gap(Gap::NoFile)]);
    let missing = source(&mut session, "Missing", "no-such-file.csv");
    let found = problems(&session, &missing);
    assert!(
        matches!(found.as_slice(), [Problem::FileUnreadable(_)]),
        "{found:?}"
    );
    assert!(
        session
            .work_out_cached(
                dageist_engine_contract::EngineContext::new(
                    engine(),
                    &dageist_engine_contract::RequestContext::within(
                        std::time::Duration::from_secs(60)
                    )
                ),
                &dageist::WorkedCache::default()
            )
            .map(|(workings, _)| workings)
            .expect("the local graph engine answers")
            .node(&missing)
            .unwrap()
            .columns
            .is_none()
    );
}

#[test]
fn a_transform_with_no_steps_gives_the_table_it_starts_from_and_an_output_writes_it() {
    let mut session = Session::new(1);
    let orders = source(&mut session, "Orders", "orders.csv");
    let transform = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: Some(orders.clone()),
            name: None,
        },
    )
    .unwrap();
    let output = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Output,
            follows: Some(transform.clone()),
            name: None,
        },
    )
    .unwrap();
    assert_eq!(columns(&session, &transform), columns(&session, &orders));
    assert_eq!(columns(&session, &output), columns(&session, &orders));
    assert_eq!(problems(&session, &output), [Problem::Gap(Gap::NoFile)]);
}

/// A transform on orders that joins customers, compares each amount with the
/// parameter `cutoff`, and counts the holidays of a list.
const STEPS: &str = r#"{
  "version": 1,
  "steps": [
    {"id": "join", "call": {"entry": "LazyFrame.join", "arguments": {
      "other": {"table": "customers"},
      "left_on": {"list": [{"expression": {"root": {"entry": "polars.col", "arguments": {"name": {"columns": ["customer"]}}}, "methods": []}}]},
      "right_on": {"list": [{"expression": {"root": {"entry": "polars.col", "arguments": {"name": {"columns": ["customer"]}}}, "methods": []}}]},
      "how": {"choice": "left"}, "maintain_order": {"choice": "left"}}}},
    {"id": "large", "call": {"entry": "LazyFrame.with_columns", "arguments": {"named_exprs": {"pairs": [[{"columns": ["large"]},
      {"expression": {"root": {"entry": "polars.col", "arguments": {"name": {"columns": ["amount"]}}},
        "methods": [{"entry": "Expr.gt", "arguments": {"other": {"expression": {"root": {"input": "cutoff"}, "methods": []}}}}]}}]]}}}},
    {"id": "holiday_count", "call": {"entry": "LazyFrame.with_columns", "arguments": {"named_exprs": {"pairs": [[{"columns": ["holiday_count"]},
      {"expression": {"root": {"input": "holidays"}, "methods": [{"entry": "Expr.len", "arguments": {}}]}}]]}}}}
  ]
}"#;

/// Orders, customers and holidays, a Parameters node with `cutoff`, and a
/// transform on orders whose inputs read them.
fn connected() -> (Session, NodeId, NodeId, NodeId) {
    let mut session = Session::new(1);
    let orders = source(&mut session, "Orders", "orders.csv");
    let customers = source(&mut session, "Customers", "customers.csv");
    let holidays = source(&mut session, "Holidays", "holidays.csv");
    let parameters = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Parameters,
            follows: None,
            name: None,
        },
    )
    .unwrap();
    edit(
        &mut session,
        Edit::SetParameter {
            node: parameters.clone(),
            name: ParameterName::new("cutoff").unwrap(),
            parameter: Parameter {
                dtype: "Int64".to_owned(),
                value: "100".to_owned(),
            },
        },
    );
    let transform = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: Some(orders),
            name: None,
        },
    )
    .unwrap();
    for from in [
        Reference::Table { node: customers },
        Reference::Column {
            node: holidays.clone(),
            column: "date".to_owned(),
        },
        Reference::Parameter {
            node: parameters.clone(),
            name: ParameterName::new("cutoff").unwrap(),
        },
    ] {
        edit(
            &mut session,
            Edit::ConnectNew {
                node: transform.clone(),
                from,
            },
        );
    }
    set_steps(&mut session, &transform, STEPS);
    (session, transform, holidays, parameters)
}

#[test]
fn a_transform_binds_tables_lists_and_values_to_the_names_its_steps_use() {
    let (session, transform, ..) = connected();
    assert_eq!(problems(&session, &transform), []);
    assert_eq!(
        columns(&session, &transform),
        [
            "order_id: Int64",
            "customer: String",
            "amount: Int64",
            "region: String",
            "large: Boolean",
            "holiday_count: UInt32",
        ]
    );
    let workings = session
        .work_out_cached(
            dageist_engine_contract::EngineContext::new(
                engine(),
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
            &dageist::WorkedCache::default(),
        )
        .map(|(workings, _)| workings)
        .expect("the local graph engine answers");
    let bindings = workings
        .node(&transform)
        .unwrap()
        .bindings
        .as_ref()
        .unwrap();
    assert_eq!(bindings.table_name.as_deref(), Some("Orders"));
    let working = working_rows(&bindings.table);
    let working = engine().working_rows_native(&working).unwrap();
    assert_eq!(working.height(), 4);
}

#[test]
fn a_target_walk_keeps_its_bindings_and_leaves_other_named_inputs_unread() {
    let (mut session, transform, holidays, parameters) = connected();
    let walk = |session: &Session| {
        let checkpoints = Cell::new(0);
        let work = session
            .work_out_targets_cached_until(
                dageist_engine_contract::EngineContext::new(
                    engine(),
                    &dageist_engine_contract::RequestContext::within(
                        std::time::Duration::from_secs(60),
                    ),
                ),
                std::slice::from_ref(&transform),
                &|| {
                    checkpoints.set(checkpoints.get() + 1);
                    false
                },
                &dageist::WorkedCache::default(),
            )
            .expect("the local graph engine answers")
            .unwrap();
        (work.0, checkpoints.get())
    };
    let (_, expected_checkpoints) = walk(&session);
    let unrelated_source = source(&mut session, "Other orders", "orders.csv");
    let unrelated = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: Some(unrelated_source.clone()),
            name: None,
        },
    )
    .unwrap();
    edit(
        &mut session,
        Edit::ConnectNew {
            node: unrelated.clone(),
            from: Reference::Column {
                node: unrelated_source.clone(),
                column: "customer".to_owned(),
            },
        },
    );

    let whole = session
        .work_out_cached(
            dageist_engine_contract::EngineContext::new(
                engine(),
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
            &dageist::WorkedCache::default(),
        )
        .map(|(workings, _)| workings)
        .expect("the local graph engine answers");
    let other = whole.node(&unrelated).unwrap().bindings.as_ref().unwrap();
    assert_eq!(
        engine()
            .describe_inputs(
                &RequestContext::within(std::time::Duration::from_secs(60)),
                &other.inputs
            )
            .unwrap()
            .len(),
        1,
    );
    let (selected, checkpoints) = walk(&session);
    assert_eq!(checkpoints, expected_checkpoints);
    assert!(selected.node(&unrelated).is_none());
    assert!(selected.node(&unrelated_source).is_none());
    assert!(selected.node(&holidays).is_some());
    assert!(selected.node(&parameters).is_some());

    let expected = whole.node(&transform).unwrap();
    let actual = selected.node(&transform).unwrap();
    assert_eq!(actual.problems, expected.problems);
    let bindings = actual.bindings.as_ref().unwrap();
    let expected_bindings = expected.bindings.as_ref().unwrap();
    assert_eq!(bindings.table_name, expected_bindings.table_name);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let named = engine()
        .describe_inputs(&request, &bindings.inputs)
        .unwrap();
    assert_eq!(named.len(), 3);
    assert_eq!(
        named,
        engine()
            .describe_inputs(&request, &expected_bindings.inputs)
            .unwrap()
    );
    let table = working_rows(&bindings.table);
    let expected_start = working_rows(&expected_bindings.table);
    assert!(same_rows(&table, &expected_start));

    let rows =
        |worked: &dageist::Worked| working_rows(&worked.report.as_ref().unwrap().output().unwrap());
    assert!(same_rows(&rows(actual), &rows(expected)));
}

#[test]
fn a_column_the_table_lacks_and_a_parameter_that_is_not_its_dtype_are_problems() {
    let (mut session, transform, holidays, parameters) = connected();
    edit(
        &mut session,
        Edit::Connect {
            node: transform.clone(),
            slot: Slot::Input(dageist_graph::InputName::new("holidays").unwrap()),
            from: Reference::Column {
                node: holidays,
                column: "day".to_owned(),
            },
        },
    );
    edit(
        &mut session,
        Edit::SetParameter {
            node: parameters.clone(),
            name: ParameterName::new("cutoff").unwrap(),
            parameter: Parameter {
                dtype: "Int64".to_owned(),
                value: "a hundred".to_owned(),
            },
        },
    );
    let found = problems(&session, &transform);
    assert!(found.contains(&Problem::NoSuchColumn {
        slot: Slot::Input(dageist_graph::InputName::new("holidays").unwrap()),
        column: "day".to_owned(),
    }));
    assert!(
        found
            .iter()
            .any(|problem| matches!(problem, Problem::InputUnreadable { .. })),
        "{found:?}"
    );
    assert!(
        problems(&session, &parameters)
            .iter()
            .any(|problem| matches!(problem, Problem::ParameterUnreadable { .. }))
    );
}

#[test]
fn a_refused_step_stops_the_transform_and_what_reads_it_gets_nothing() {
    let (mut session, transform, ..) = connected();
    edit(
        &mut session,
        Edit::RemoveInput {
            node: transform.clone(),
            name: dageist_graph::InputName::new("customers").unwrap(),
        },
    );
    let output = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Output,
            follows: Some(transform.clone()),
            name: None,
        },
    )
    .unwrap();
    assert_eq!(problems(&session, &transform), [Problem::StepsStopped]);
    assert!(
        problems(&session, &output).contains(&Problem::NoTableGiven {
            slot: Slot::Written,
            from: transform,
        })
    );
}

#[test]
fn what_feeds_a_list_input_is_any_table_before_the_transform() {
    let (session, transform, ..) = connected();
    let feeds = session.graph().feeds(&transform, Some(InputKind::List));
    assert_eq!(feeds.len(), 3, "{feeds:?}");
}

#[test]
fn an_edit_against_an_old_revision_is_stale_and_changes_nothing() {
    let mut session = Session::new(7);
    let before = session.graph().clone();
    assert_eq!(
        session.edit_graph(
            6,
            &Edit::Add {
                id: NodeId::mint(),
                kind: Kind::Source,
                follows: None,
                name: None,
            },
        ),
        Err(Stale {
            asked: 6,
            current: 7
        })
    );
    assert_eq!(session.graph(), &before);
}

#[test]
fn work_done_on_a_session_holds_for_a_live_session_only_while_no_revision_it_used_has_moved() {
    let mut session = Session::new(1);
    let transform = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: None,
            name: None,
        },
    )
    .unwrap();
    let before = session.clone();
    assert!(before.same_work(&session));

    // A move of a node changes the layout and nothing a walk reads.
    let layout = session.layout_revision();
    session
        .set_bounds(
            layout,
            &transform,
            NodeBounds {
                position: CanvasPosition { x: 10, y: 20 },
                size: None,
            },
        )
        .unwrap()
        .unwrap();
    assert!(before.same_work(&session));

    let mut edited_document = session.clone();
    set_steps(
        &mut edited_document,
        &transform,
        r#"{"version":1,"steps":[{"id":"step","call":{"entry":"LazyFrame.reverse","arguments":{}}}]}"#,
    );
    assert!(!before.same_work(&edited_document));

    let mut edited_graph = session.clone();
    edit(
        &mut edited_graph,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Source,
            follows: None,
            name: None,
        },
    );
    assert!(!before.same_work(&edited_graph));
}

#[test]
fn a_transform_has_a_document_of_its_own_and_removing_it_drops_its_document_and_frame() {
    let mut session = Session::new(1);
    let transform = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: None,
            name: None,
        },
    )
    .unwrap();
    let (document, revision) = session.document(&transform).unwrap();
    assert!(document.steps().is_empty());
    assert_eq!(revision, 1);
    let bounds = NodeBounds {
        position: CanvasPosition { x: 10, y: 20 },
        size: None,
    };
    let layout = session.layout_revision();
    session
        .set_bounds(layout, &transform, bounds)
        .unwrap()
        .unwrap();
    assert_eq!(session.layout_revision(), layout + 1);
    // Moving the node leaves the graph's revision where it was.
    assert_eq!(session.graph_revision(), 2);
    edit(
        &mut session,
        Edit::Remove {
            node: transform.clone(),
        },
    );
    assert!(session.document(&transform).is_none());
    assert_eq!(session.layout().bounds(&transform), None);
    assert_eq!(session.layout_revision(), layout + 2);
}

#[test]
fn a_document_edit_against_an_old_revision_is_stale() {
    let mut session = Session::new(1);
    let transform = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: None,
            name: None,
        },
    )
    .unwrap();
    let edited = session.edit_document(&transform, 0, |document| Ok::<_, ()>(document.clone()));
    assert!(matches!(edited, Err(dageist::DocumentError::Stale(_))));
    let made = session.edit_document(&transform, 1, |document| Ok::<_, ()>(document.clone()));
    assert_eq!(made, Ok(Ok(2)));
}

#[test]
fn a_session_saved_and_read_back_holds_the_same_graph_layout_and_steps() {
    let (mut session, transform, ..) = connected();
    let revision = session.layout_revision();
    session
        .set_bounds(
            revision,
            &transform,
            NodeBounds {
                position: CanvasPosition { x: 400, y: 20 },
                size: None,
            },
        )
        .unwrap()
        .unwrap();
    let saved = session.saved();
    assert_eq!(saved.documents.len(), 1);
    let read = Session::from_saved(saved.clone(), 9, TimeZonePolicy::Validate).unwrap();
    assert_eq!(read.saved(), saved);
    assert_eq!(read.graph_revision(), 9);
    assert_eq!(read.document(&transform).unwrap().1, 9);
    // The steps read back are the steps written, and work the graph out the same.
    assert_eq!(columns(&read, &transform), columns(&session, &transform));
}

#[test]
fn a_transform_saved_without_steps_starts_with_none_and_other_steps_are_refused() {
    let (session, transform, holidays, _) = connected();
    let mut saved = session.saved();
    saved.documents.remove(&transform);
    let read = Session::from_saved(saved.clone(), 1, TimeZonePolicy::Validate).unwrap();
    assert!(read.document(&transform).unwrap().0.steps().is_empty());
    saved
        .documents
        .insert(transform.clone(), "{\"version\": 1}".to_owned());
    let refused = Session::from_saved(saved.clone(), 1, TimeZonePolicy::Validate).unwrap_err();
    assert!(matches!(refused, dageist::SavedError::UnreadSteps { node, .. } if node == transform));
    saved.documents.remove(&transform);
    saved.documents.insert(holidays.clone(), "{}".to_owned());
    let refused = Session::from_saved(saved, 1, TimeZonePolicy::Validate).unwrap_err();
    assert!(matches!(refused, dageist::SavedError::NotATransform(node) if node == holidays));
}

#[test]
fn a_session_saved_to_a_workspace_opens_as_it_was() {
    let root =
        std::env::temp_dir().join(format!("dageist-session-workspace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (session, transform, ..) = connected();
    let workspace = dageist::workspace::Workspace::create(
        &root,
        &session.saved(),
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .unwrap();
    workspace.close().unwrap();
    let (_, saved) = dageist::workspace::Workspace::open(
        &root,
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .unwrap();
    let read = Session::from_saved(saved, 1, TimeZonePolicy::Validate).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(read.saved(), session.saved());
    assert_eq!(columns(&read, &transform), columns(&session, &transform));
}
