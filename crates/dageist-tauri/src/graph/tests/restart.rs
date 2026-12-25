//! A worker that ends during the walk of the graph is started again, through the real engine
//! client and a controlled worker that speaks the real protocol, and the command that met the end
//! is answered as it would have been had the worker not ended. Where the worker ends again, the
//! command says that the engine stopped, and the next walk after the engine is started again
//! succeeds. A worker that ends while it is idle leaves the frame it issued stale, and the walk
//! that meets the stale frame is made again too.

use dageist_engine_contract::polars::PolarsEngine;
use dageist_engine_contract::{
    DocumentRuns, FrameCaching, FrameColumns, FrameRows, FrameScans, FrameSchemas, InputReads,
    Previews, SampleTables, StoredTables,
};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::num::NonZeroU64;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::wire::{
    BuildIdentity, Capability, ControlBody, Epoch, FRAME_HEADER_LEN, FrameHeader, FrameKind,
    HandleKind, PROTOCOL_VERSION, RequestId, Welcome, WireColumnDescription, WireControl,
    WireEngineError, WireFrame, WireHandle, WireOperation, WireReply, WireResult,
};
use dageist_engine_contract::{
    Block, Call, ColumnDescription, ConnectedColumn, DocumentDtype, DocumentExecution,
    DocumentGate, DocumentMode, Dtype, EngineError, FileFormat, Frame, InputDescription,
    InputError, Inputs, LiteralValue, OperationResult, ParquetTable, Preview, RequestContext,
    SampleSpec, Scalar, Schema, StaleHandle, StepId, Table, TableMetadata, TableRef,
    TimeZonePolicy, WorkingRows,
};
use dageist_graph::{Edit, File, Format, Kind, NodeId};
use serde_json::{Value, json};

use super::recovery::{Scratch, graph_edit};
use super::{Session, Workspace};
use crate::failure::ErrorView;
use crate::graph::{GraphEditRequest, edit_graph_view, graph_view, open_workspace_view};
use crate::startup::retry_engine_view;

const PEER_ENV: &str = "DAGEIST_TEST_RESTART_PEER";
const PEER_TEST: &str = "graph::tests::restart::a_controlled_graph_worker";

/// The file the first launches of the controlled worker are told apart by.
const LAUNCHES: &str = "launches";
/// The file that says how many of the first launches end at their first request.
const ENDING: &str = "ending";
/// The file that says how many of the first launches end, idle, once they have answered a scan.
const IDLE: &str = "idle";
/// The file that says how many of the first launches answer their first request with an error
/// of a kind that only the client may conclude.
const VIOLATING: &str = "violating";
/// The file a launch that ended idle leaves behind.
const IDLE_EXIT: &str = "idle-exit";

/// The count that the file `name` of `root` holds, or 0 where there is none.
fn count_in(root: &Path, name: &str) -> usize {
    fs::read_to_string(root.join(name)).map_or(0, |contents| contents.parse().unwrap())
}

fn read_control(input: &mut impl Read) -> Option<WireControl> {
    let mut bytes = [0; FRAME_HEADER_LEN];
    if input.read(&mut bytes[..1]).expect("read control") == 0 {
        return None;
    }
    input.read_exact(&mut bytes[1..]).unwrap();
    let header = FrameHeader::decode(bytes).unwrap();
    let mut payload = vec![0; header.payload_len()];
    input.read_exact(&mut payload).unwrap();
    Some(WireControl::decode(&header.finish(payload).unwrap()).unwrap())
}

fn frame_out(output: &mut impl Write, frame: &WireFrame) {
    output.write_all(&frame.header().encode()).unwrap();
    output.write_all(frame.payload()).unwrap();
    output.flush().unwrap();
}

fn control_out(output: &mut impl Write, epoch: Epoch, id: Option<RequestId>, body: ControlBody) {
    let control = WireControl::new(epoch, id, body).unwrap().encode().unwrap();
    frame_out(output, &control);
}

/// The controlled worker. It welcomes every launch with the capabilities the host needs. The first
/// launches the scenario names end at their first request, as a worker killed during a walk does;
/// every launch after them answers the scans and the column reads of the walk with the native
/// engine's answers.
#[test]
#[ignore = "runs only as the owned graph worker"]
fn a_controlled_graph_worker() {
    let Some(root) = std::env::var_os(PEER_ENV).map(PathBuf::from) else {
        return;
    };
    let ending = count_in(&root, ENDING);
    let idle = count_in(&root, IDLE);
    let violating = count_in(&root, VIOLATING);
    let mut input = std::io::stdin().lock();
    // The test harness prints on stderr. The real supervisor's stdout pipe is descriptor 3.
    let mut output = OpenOptions::new().write(true).open("/dev/fd/3").unwrap();
    let opening = read_control(&mut input).expect("the client sends Hello");
    let epoch = opening.epoch();
    let ControlBody::Hello(hello) = opening.into_body() else {
        panic!("expected Hello");
    };
    assert_eq!(hello.version, PROTOCOL_VERSION);
    let launches = root.join(LAUNCHES);
    let ordinal = fs::read_to_string(&launches).map_or(1, |prior| prior.lines().count() + 1);
    writeln!(
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&launches)
            .unwrap(),
        "{}",
        epoch.get()
    )
    .unwrap();
    control_out(
        &mut output,
        epoch,
        None,
        ControlBody::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            compatibility: hello.compatibility,
            time_zone_policy: hello.time_zone_policy,
            capabilities: vec![
                Capability::Questions,
                Capability::Frames,
                Capability::Tables,
                Capability::Documents,
            ],
            build: BuildIdentity::from_bytes([1; 32]),
        }),
    );

    let native = crate::test_support::fixture_engine();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let mut next = NonZeroU64::MIN;
    let mut frames: HashMap<WireHandle, Frame> = HashMap::new();
    let mut violated = false;
    while let Some(control) = read_control(&mut input) {
        assert_eq!(control.epoch(), epoch);
        let id = control.request_id();
        let body = control.into_body();
        if let ControlBody::Release(handles) = body {
            for handle in handles {
                assert!(frames.remove(&handle).is_some());
            }
            continue;
        }
        let ControlBody::Request(message) = body else {
            panic!("expected one actual walk request");
        };
        let id = id.expect("a request is scoped");
        if ordinal <= ending {
            // Killed during the walk: gone without a reply.
            return;
        }
        if ordinal <= violating && !std::mem::replace(&mut violated, true) {
            // A worker concluding that the engine stopped, which only the client may conclude. The
            // wire type cannot hold the conclusion, so the frame is written as text.
            let own = EngineError::request("engine subprocess", "the worker's");
            let reply = WireReply::Scan(WireResult::Engine(WireEngineError::from_model(&own)));
            let written = WireControl::new(epoch, Some(id), ControlBody::Reply(reply))
                .unwrap()
                .encode()
                .unwrap();
            let payload = String::from_utf8(written.payload().to_vec()).unwrap();
            assert!(payload.contains(r#""kind":"request""#));
            let payload = payload.replace(r#""kind":"request""#, r#""kind":"stopped""#);
            frame_out(
                &mut output,
                &WireFrame::new(FrameKind::Control, payload.into_bytes()).unwrap(),
            );
            continue;
        }
        let reply = match message.operation {
            WireOperation::Scan { path, format } => {
                let frame = native
                    .scan(&request, &path.into_path().unwrap(), format.into())
                    .expect("the native engine scans the source");
                let handle = WireHandle::new(epoch, next, HandleKind::Frame);
                next = next.checked_add(1).unwrap();
                frames.insert(handle, frame);
                WireReply::Scan(WireResult::Value(handle))
            }
            WireOperation::Columns { frame } => {
                let columns = native
                    .columns(&request, &frames[&frame])
                    .expect("the native engine reads the columns");
                WireReply::Columns(WireResult::Value(
                    columns.iter().map(WireColumnDescription::from).collect(),
                ))
            }
            other => panic!("unexpected walk operation: {other:?}"),
        };
        let scanned = matches!(reply, WireReply::Scan(_));
        control_out(&mut output, epoch, Some(id), ControlBody::Reply(reply));
        if scanned && ordinal <= idle {
            // Ended while idle: the frame it issued belongs to a worker that is gone.
            fs::write(root.join(IDLE_EXIT), []).unwrap();
            return;
        }
    }
}

/// A workspace of one source, kept on disk and worked out through a supervised controlled worker
/// whose first `ending` launches end at their first request.
struct Fixture {
    scratch: Scratch,
    worker: Arc<EngineClient>,
    workspace: Workspace,
    source: NodeId,
}

impl Fixture {
    fn new(ending: usize) -> Self {
        Self::configured(ending, 0, 0, |worker, _| worker)
    }

    /// A fixture whose first `ending` launches end at their first request, whose first `idle`
    /// launches end once they have answered a scan and whose first `violating` launches answer
    /// their first request with a kind of error that only the client may conclude, working out
    /// through the engine `wrap` makes of the supervised worker.
    fn configured(
        ending: usize,
        idle: usize,
        violating: usize,
        wrap: impl FnOnce(Arc<EngineClient>, &Path) -> Arc<dyn PolarsEngine>,
    ) -> Self {
        let scratch = Scratch::new();
        let root = scratch.0.clone();
        fs::write(root.join(ENDING), ending.to_string()).unwrap();
        fs::write(root.join(IDLE), idle.to_string()).unwrap();
        fs::write(root.join(VIOLATING), violating.to_string()).unwrap();
        fs::write(root.join("source.csv"), "value\n1\n2\n3\n").unwrap();
        let mut session = Session::new(1);
        let source = graph_edit(
            &mut session,
            Edit::Add {
                id: NodeId::mint(),
                kind: Kind::Source,
                follows: None,
                name: None,
            },
        )
        .expect("an added source");
        graph_edit(
            &mut session,
            Edit::SetFile {
                node: source.clone(),
                file: Some(File {
                    path: root.join("source.csv").to_str().unwrap().to_owned(),
                    format: Format::Csv,
                }),
            },
        );
        let worker = Arc::new(
            EngineClient::new(WorkerLaunch {
                executable: PathBuf::from("/bin/sh"),
                arguments: vec![
                    "-c".into(),
                    format!(r#"root="$1"; shift; {PEER_ENV}="$root" exec "$@" 3>&1 1>&2"#).into(),
                    "graph-restart-peer".into(),
                    root.as_os_str().to_owned(),
                    std::env::current_exe().unwrap().into_os_string(),
                    "--exact".into(),
                    PEER_TEST.into(),
                    "--ignored".into(),
                    "--nocapture".into(),
                ],
                environment: Vec::new(),
                spill_root: root.join("spill"),
                compatibility: dageist_catalog::compatibility_digest(),
                time_zone_policy: TimeZonePolicy::Validate,
            })
            .expect("the supervisor"),
        );
        let kept = dageist::workspace::Workspace::create(
            &root.join("workspace"),
            &session.saved(),
            dageist::unsigned_author(),
            dageist::workspace::Options::default(),
        )
        .expect("the test workspace is saved");
        let workspace = Workspace::kept(session, kept, wrap(worker.clone(), &root))
            .supervised_by(worker.clone());
        Self {
            scratch,
            worker,
            workspace,
            source,
        }
    }

    fn launches(&self) -> usize {
        fs::read_to_string(self.scratch.0.join(LAUNCHES))
            .map_or(0, |launches| launches.lines().count())
    }

    fn revision(&self) -> u64 {
        self.workspace.snapshot().graph_revision()
    }

    fn folder(&self) -> PathBuf {
        self.scratch.0.join("workspace")
    }

    fn rename(&self) -> GraphEditRequest {
        serde_json::from_value(json!({
            "edit": "rename",
            "node": self.source.to_string(),
            "name": "Renamed",
        }))
        .expect("a rename")
    }

    fn finish(self) {
        self.worker
            .shutdown()
            .expect("the controlled worker is reaped");
        self.workspace.close().expect("the workspace closes");
    }
}

/// What a failed command ended in, as the view reads it.
fn kind_of(error: &ErrorView) -> Value {
    serde_json::to_value(error).expect("an error view")["kind"].clone()
}

fn only_node(graph: &Value, source: &NodeId) {
    let nodes = graph["nodes"].as_array().expect("a list of nodes");
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0]["id"], source.as_str());
    assert_eq!(nodes[0]["problems"], json!([]));
    assert_eq!(
        nodes[0]["columns"],
        json!([{ "name": "value", "dtype": "Int64" }])
    );
}

#[test]
fn a_graph_read_met_by_a_worker_killed_in_its_walk_is_answered_by_the_restarted_worker() {
    let fixture = Fixture::new(1);

    let graph = graph_view(&fixture.workspace).expect("the walk is made again");

    only_node(&serde_json::to_value(graph).unwrap(), &fixture.source);
    assert_eq!(fixture.launches(), 2, "the worker was started again once");
    fixture.finish();
}

#[test]
fn a_graph_edit_met_by_a_worker_killed_in_its_walk_is_made_after_the_restart() {
    let fixture = Fixture::new(1);

    let answer = edit_graph_view(&fixture.workspace, fixture.revision(), &fixture.rename())
        .expect("the walk of the edit is made again");

    let answer = serde_json::to_value(answer).unwrap();
    assert_eq!(answer["kind"], "edited");
    only_node(&answer["graph"], &fixture.source);
    assert_eq!(answer["graph"]["nodes"][0]["name"], "Renamed");
    assert_eq!(fixture.launches(), 2);
    fixture.finish();
}

#[test]
fn the_opening_of_a_workspace_met_by_a_worker_killed_in_its_walk_is_made_after_the_restart() {
    let fixture = Fixture::new(1);
    let folder = fixture.folder();

    let graph = open_workspace_view(&fixture.workspace, folder.to_str().unwrap())
        .expect("the walk of the opening is made again");

    only_node(&serde_json::to_value(graph).unwrap(), &fixture.source);
    assert_eq!(fixture.launches(), 2);
    fixture.finish();
}

#[test]
fn a_worker_killed_twice_says_the_engine_stopped_and_the_next_walk_after_a_retry_succeeds() {
    let fixture = Fixture::new(2);

    let stopped = graph_view(&fixture.workspace).expect_err("the walk met two ended workers");
    assert_eq!(kind_of(&stopped), "engineStopped");
    assert_eq!(
        fixture.launches(),
        2,
        "the walk is made again once, no more"
    );

    // The failure stays until the engine is started again: no third worker is launched for it.
    let again = graph_view(&fixture.workspace).expect_err("the failure is latched");
    assert_eq!(kind_of(&again), "engineStopped");
    assert_eq!(fixture.launches(), 2);
    let edit = edit_graph_view(&fixture.workspace, fixture.revision(), &fixture.rename())
        .expect_err("an edit that cannot be walked reports the stop");
    assert_eq!(kind_of(&edit), "engineStopped");

    retry_engine_view(&fixture.worker).expect("a third worker is ready");
    assert_eq!(fixture.launches(), 3);
    let graph = graph_view(&fixture.workspace).expect("the next walk succeeds");
    only_node(&serde_json::to_value(graph).unwrap(), &fixture.source);
    assert_eq!(fixture.launches(), 3);
    fixture.finish();
}

#[test]
fn a_worker_the_retry_started_that_ends_at_its_first_request_is_a_stop_the_next_retry_clears() {
    let fixture = Fixture::new(3);
    graph_view(&fixture.workspace).expect_err("two ended workers");

    // The third worker welcomes the retry and ends only at the walk's first request. A worker that
    // has completed no request is not replaced by itself, so the stop is left for the view to say.
    retry_engine_view(&fixture.worker).expect("the third worker is ready");
    assert_eq!(fixture.launches(), 3);
    let stopped = graph_view(&fixture.workspace).expect_err("the third worker ends in the walk");
    assert_eq!(kind_of(&stopped), "engineStopped");
    assert_eq!(fixture.launches(), 3);

    retry_engine_view(&fixture.worker).expect("the fourth worker is ready");
    let graph = graph_view(&fixture.workspace).expect("the next walk succeeds");
    only_node(&serde_json::to_value(graph).unwrap(), &fixture.source);
    assert_eq!(fixture.launches(), 4);
    fixture.finish();
}

macro_rules! delegate {
    ($(fn $name:ident($($argument:ident: $kind:ty),*) -> $result:ty;)*) => {
        $(fn $name(&self, $($argument: $kind),*) -> $result {
            self.worker.$name($($argument),*)
        })*
    };
}

/// The supervised worker, except that after its first scan it waits for the controlled worker to
/// have ended idle and for the client to have started another. It then asks the old frame, as the
/// walk does, and records how the engine refused it.
struct AfterAnIdleEnd {
    worker: Arc<EngineClient>,
    root: PathBuf,
    scanned: Mutex<bool>,
    refused: Mutex<Vec<Refusal>>,
}

/// How the engine refused a read of the old frame.
#[derive(Debug, PartialEq, Eq)]
struct Refusal {
    stopped: bool,
    stale: Option<StaleHandle>,
}

impl AfterAnIdleEnd {
    fn new(worker: Arc<EngineClient>, root: &Path) -> Self {
        Self {
            worker,
            root: root.to_owned(),
            scanned: Mutex::new(false),
            refused: Mutex::new(Vec::new()),
        }
    }

    /// Waits until the controlled worker left its mark, then until a scan is answered by the
    /// worker the client started after it, which makes every frame of the first one stale.
    fn await_the_next_worker(&self, request: &RequestContext, path: &Path, format: FileFormat) {
        let limit = Instant::now() + Duration::from_secs(20);
        while !self.root.join(IDLE_EXIT).is_file() {
            assert!(Instant::now() < limit, "the controlled worker did not end");
            std::thread::yield_now();
        }
        // The client may not have seen the end yet, and then the scan meets it as a stop.
        while let Err(QueryError::Engine(error)) = self.worker.scan(request, path, format) {
            assert!(error.is_engine_ended(), "{error}");
            assert!(Instant::now() < limit, "no worker took the scan: {error}");
        }
    }
}

impl LocalPolarsQuestions for AfterAnIdleEnd {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        self.worker.time_zone_policy()
    }

    delegate! {
        fn literal_dtype(request: &RequestContext, value: &LiteralValue)
            -> Result<Option<Dtype>, QueryError<LiteralError>>;
        fn cast_literal(request: &RequestContext, value: &LiteralValue, dtype: &DocumentDtype)
            -> Result<Scalar, QueryError<LiteralError>>;
        fn parse_date(request: &RequestContext, date: &str) -> Result<String, QueryError<DateParseError>>;
        fn check_pattern(request: &RequestContext, pattern: &str) -> Result<(), QueryError<PatternError>>;
        fn check_json_path(request: &RequestContext, path: &str) -> Result<(), QueryError<PatternError>>;
        fn pattern_groups(request: &RequestContext, pattern: &str) -> Result<Vec<String>, QueryError<PatternError>>;
        fn matching_names(request: &RequestContext, pattern: &str, names: &[String]) -> Result<Vec<String>, QueryError<PatternError>>;
        fn check_duration(request: &RequestContext, duration: &str, using: DurationUse, on: &TemporalDtype)
            -> Result<(), QueryError<DurationError>>;
        fn range_count(request: &RequestContext, range: &RangeRequest)
            -> Result<RangeCount, QueryError<RangeError>>;
    }
}

impl FrameCaching for AfterAnIdleEnd {}

impl FrameScans for AfterAnIdleEnd {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        let frame = self.worker.scan(request, path, format)?;
        let first = !std::mem::replace(&mut *self.scanned.lock().unwrap(), true);
        if first {
            self.await_the_next_worker(request, path, format);
        }
        Ok(frame)
    }

    fn read_file(
        &self,
        request: &RequestContext,
        reader: &Call,
        file: &Path,
    ) -> OperationResult<Frame> {
        self.worker.read_file(request, reader, file)
    }

    fn empty_frame(&self, request: &RequestContext) -> OperationResult<Frame> {
        self.worker.empty_frame(request)
    }
}

impl FrameSchemas for AfterAnIdleEnd {
    delegate! {
        fn schema(request: &RequestContext, frame: &Frame) -> OperationResult<Schema>;
    }
}

impl FrameColumns for AfterAnIdleEnd {
    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        let columns = self.worker.columns(request, frame);
        if let Err(QueryError::Engine(error)) = &columns {
            self.refused.lock().unwrap().push(Refusal {
                stopped: error.is_stopped(),
                stale: error.stale(),
            });
        }
        columns
    }
}

impl FrameRows for AfterAnIdleEnd {
    delegate! {
        fn working_rows(request: &RequestContext, frame: &Frame, rows: usize, stop: &dyn Fn() -> bool)
            -> OperationResult<Option<WorkingRows>>;
    }
}

impl DocumentRuns for AfterAnIdleEnd {
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        self.worker
            .execute_document(request, inputs, mode, steps, gate)
    }
}

impl Previews for AfterAnIdleEnd {
    delegate! {
        fn render_preview(request: &RequestContext, rows: &WorkingRows) -> OperationResult<Preview>;
    }
}

impl InputReads for AfterAnIdleEnd {
    delegate! {
        fn read_column(request: &RequestContext, frame: &Frame, column: &str)
            -> Result<ConnectedColumn, QueryError<InputError>>;
        fn parse_parameter(request: &RequestContext, dtype: &str, string: &str) -> Result<Scalar, QueryError<InputError>>;
        fn describe_inputs(request: &RequestContext, inputs: &Inputs) -> Result<Vec<InputDescription>, QueryError<InputError>>;
    }
}

impl SampleTables for AfterAnIdleEnd {
    delegate! {
        fn generate_sample(request: &RequestContext, directory: &Path, spec: SampleSpec)
            -> OperationResult<Vec<PathBuf>>;
        fn load_keys(request: &RequestContext, directory: &Path, key_column: &str, keys: u32) -> OperationResult<Table>;
    }
}

impl StoredTables for AfterAnIdleEnd {
    delegate! {
        fn open_parquet(request: &RequestContext, directory: &Path) -> OperationResult<ParquetTable>;
        fn table_metadata(request: &RequestContext, table: TableRef<'_>) -> OperationResult<TableMetadata>;
        fn block(request: &RequestContext, table: TableRef<'_>, offset: usize, length: usize, columns: &[String])
            -> OperationResult<Block>;
    }
}

/// A frame of a worker that failed is refused with the failure that ended the worker, a stopped
/// engine, and not as a stale handle, which the client keeps for a worker that retired in order.
/// The walk that meets the refusal is made again all the same.
#[test]
fn a_frame_a_worker_issued_before_it_ended_idle_is_refused_as_a_stop_and_the_walk_is_made_again() {
    let observed: Arc<Mutex<Option<Arc<AfterAnIdleEnd>>>> = Arc::default();
    let seen = Arc::clone(&observed);
    let fixture = Fixture::configured(0, 1, 0, move |worker, root| {
        let engine = Arc::new(AfterAnIdleEnd::new(worker, root));
        *seen.lock().unwrap() = Some(Arc::clone(&engine));
        engine
    });
    let engine = observed
        .lock()
        .unwrap()
        .take()
        .expect("the engine was made");

    let graph = graph_view(&fixture.workspace).expect("the walk is made again");

    only_node(&serde_json::to_value(graph).unwrap(), &fixture.source);
    assert_eq!(
        *engine.refused.lock().unwrap(),
        [Refusal {
            stopped: true,
            stale: None
        }],
        "the columns of the old frame were refused once, as a stop"
    );
    assert_eq!(
        fixture.launches(),
        2,
        "one worker ended idle, the next served"
    );
    fixture.finish();
}

/// A worker's reply that the engine stopped is not a stop the client concluded, whatever words it
/// uses: the client does not take it, retires the worker that sent it and starts another, on which
/// the walk is made again.
#[test]
fn a_worker_that_sends_the_clients_own_kind_of_error_is_retired_and_replaced() {
    let fixture = Fixture::configured(0, 0, 1, |worker, _| worker);

    let graph = graph_view(&fixture.workspace).expect("the walk is made again on another worker");

    only_node(&serde_json::to_value(graph).unwrap(), &fixture.source);
    assert_eq!(
        fixture.launches(),
        2,
        "the worker that sent the kind is not asked again"
    );
    fixture.finish();
}
