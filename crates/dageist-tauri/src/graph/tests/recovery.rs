use dageist_engine_contract::{
    DocumentRuns, FrameCaching, FrameColumns, FrameRows, FrameScans, FrameSchemas, InputReads,
    Previews, SampleTables, StoredTables,
};
use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerFailure, WorkerLaunch};
use dageist_engine_contract::polars::{
    DateReadError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, MomentDtype,
    PatternError, QueryError, RangeCount, RangeError, RangeRequest,
};
use dageist_engine_contract::wire::{
    BuildIdentity, Capability, ControlBody, FRAME_HEADER_LEN, FrameHeader, PROTOCOL_VERSION,
    Welcome, WireControl, WireOperation, WireQuery,
};
use dageist_engine_contract::{
    Block, ColumnDescription, ConnectedColumn, DocumentDtype, DocumentExecution, DocumentGate,
    DocumentMode, Dtype, EngineError, FileFormat, Frame, FrameCache, InputDescription, InputError,
    Inputs, LiteralValue, OperationResult, ParquetTable, Preview, RequestContext, SampleSpec,
    Scalar, Schema, StepId, Table, TableMetadata, TableRef, TimeZonePolicy, WorkingRows,
};
use dageist_graph::{Edit, File, Format, Kind, NodeId};
use dageist_polars::InProcessEngine;
use serde_json::json;

use super::{Session, Workspace, folder, git, graph_view};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Scan(usize),
    Plan(usize),
    Collect(usize),
    Count(usize),
    Preview(usize),
}

struct WalkState {
    generation: usize,
    interruption: Option<EngineError>,
    retired_rows: Option<Arc<WorkerFailure>>,
    /// Whether the retired rows' worker ended for passing its memory threshold.
    retired_for_memory: bool,
    before_scan: Option<Box<dyn FnOnce() + Send>>,
    operations: Vec<Operation>,
    scans: Vec<(u64, Instant)>,
}

/// Distinct native handle owners read and plan the same saved graph. Only the retirement is
/// injected. Reusing an earlier frame in a later attempt cannot succeed.
pub(crate) struct RecoveringEngine {
    native: [InProcessEngine; 2],
    cache_frames: bool,
    state: Mutex<WalkState>,
}

impl RecoveringEngine {
    fn new(interruption: Option<EngineError>) -> Self {
        Self {
            native: [InProcessEngine::new(), InProcessEngine::new()],
            cache_frames: false,
            state: Mutex::new(WalkState {
                generation: 0,
                interruption,
                retired_rows: None,
                retired_for_memory: false,
                before_scan: None,
                operations: Vec::new(),
                scans: Vec::new(),
            }),
        }
    }

    pub(crate) fn preparing_rows() -> Self {
        Self::new(None)
    }

    pub(crate) fn caching_frames() -> Self {
        Self {
            cache_frames: true,
            ..Self::new(None)
        }
    }

    pub(crate) fn retire_rows(&self, retired_rows: Arc<WorkerFailure>) {
        let mut state = self.state.lock().unwrap();
        assert_eq!(state.generation, 0);
        state.generation = 1;
        state.retired_rows = Some(retired_rows);
    }

    /// As [`Self::retire_rows`], for a worker that ended for passing its memory threshold.
    pub(crate) fn retire_rows_for_memory(&self, retired_rows: Arc<WorkerFailure>) {
        self.retire_rows(retired_rows);
        self.state.lock().unwrap().retired_for_memory = true;
    }

    pub(crate) fn take_operations(&self) -> Vec<Operation> {
        std::mem::take(&mut self.state.lock().unwrap().operations)
    }

    fn generation(&self) -> usize {
        self.state.lock().unwrap().generation
    }

    fn frame_owner(&self, source: &Frame) -> &InProcessEngine {
        let native = &self.native[self.generation()];
        native
            .frame_native(source)
            .expect("the frame came from the current generation");
        native
    }

    fn rows_owner(&self, source: &WorkingRows) -> OperationResult<(usize, &InProcessEngine)> {
        let state = self.state.lock().unwrap();
        let native = &self.native[state.generation];
        if native.working_rows_native(source).is_ok() {
            return Ok((state.generation, native));
        }
        self.native[0]
            .working_rows_native(source)
            .expect("the original rows owner");
        let failure = Arc::clone(
            state
                .retired_rows
                .as_ref()
                .expect("that generation retired"),
        );
        let for_memory = state.retired_for_memory;
        drop(state);
        Err(QueryError::Engine(if for_memory {
            EngineError::out_of_memory("engine subprocess", failure)
        } else {
            EngineError::stopped("engine subprocess", failure)
        }))
    }
}

macro_rules! unused_operations {
    ($(fn $name:ident($($argument:ident: $ty:ty),*) -> $result:ty;)*) => {
        $(fn $name(&self, $($argument: $ty),*) -> $result {
            panic!(concat!("unexpected graph retry operation: ", stringify!($name)));
        })*
    };
}

impl LocalPolarsQuestions for RecoveringEngine {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        TimeZonePolicy::Validate
    }

    unused_operations! {
        fn literal_dtype(_request: &RequestContext, _value: &LiteralValue)
            -> Result<Option<Dtype>, QueryError<LiteralError>>;
        fn typed_literal(_request: &RequestContext, _value: &LiteralValue, _dtype: &DocumentDtype)
            -> Result<Scalar, QueryError<LiteralError>>;
        fn read_date(_request: &RequestContext, _text: &str) -> Result<String, QueryError<DateReadError>>;
        fn check_pattern(_request: &RequestContext, _text: &str) -> Result<(), QueryError<PatternError>>;
        fn pattern_groups(_request: &RequestContext, _text: &str) -> Result<Vec<String>, QueryError<PatternError>>;
        fn check_duration(_request: &RequestContext, _text: &str, _using: DurationUse, _on: &MomentDtype)
            -> Result<(), QueryError<DurationError>>;
        fn range_count(_request: &RequestContext, _range: &RangeRequest)
            -> Result<RangeCount, QueryError<RangeError>>;
    }
}

impl FrameCaching for RecoveringEngine {
    fn frame_cache(&self) -> Option<&dyn FrameCache> {
        if self.cache_frames {
            self.native[self.generation()].frame_cache()
        } else {
            None
        }
    }
}

impl FrameScans for RecoveringEngine {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        let before_scan = self.state.lock().unwrap().before_scan.take();
        if let Some(before_scan) = before_scan {
            before_scan();
        }
        let generation = self.generation();
        let frame = self.native[generation].scan(request, path, format)?;
        let mut state = self.state.lock().unwrap();
        state.operations.push(Operation::Scan(generation));
        state.scans.push((request.id(), request.deadline()));
        Ok(frame)
    }
}

impl FrameSchemas for RecoveringEngine {
    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        self.frame_owner(frame).schema(request, frame)
    }
}

impl FrameColumns for RecoveringEngine {
    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        self.frame_owner(frame).columns(request, frame)
    }
}

impl FrameRows for RecoveringEngine {
    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        limit: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        let generation = self.generation();
        let rows = self
            .frame_owner(frame)
            .working_rows(request, frame, limit, stop)?;
        if rows.is_some() {
            self.state
                .lock()
                .unwrap()
                .operations
                .push(Operation::Collect(generation));
        }
        Ok(rows)
    }
}

impl DocumentRuns for RecoveringEngine {
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        let native = match &mode {
            DocumentMode::Plan { source, .. } => {
                let native = self.frame_owner(source);
                let mut state = self.state.lock().unwrap();
                let generation = state.generation;
                state.operations.push(Operation::Plan(generation));
                if let Some(interruption) = state.interruption.take() {
                    state.generation += 1;
                    return Err(QueryError::Engine(interruption));
                }
                native
            }
            DocumentMode::Counted(source) => {
                let (generation, native) = self.rows_owner(source)?;
                self.state
                    .lock()
                    .unwrap()
                    .operations
                    .push(Operation::Count(generation));
                native
            }
            DocumentMode::Preview { source, .. } => {
                let (generation, native) = self.rows_owner(source)?;
                self.state
                    .lock()
                    .unwrap()
                    .operations
                    .push(Operation::Preview(generation));
                native
            }
        };
        native.execute_document(request, inputs, mode, steps, gate)
    }
}

impl Previews for RecoveringEngine {
    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        let (_, native) = self.rows_owner(rows)?;
        native.render_preview(request, rows)
    }
}

impl InputReads for RecoveringEngine {
    unused_operations! {
        fn read_column(_request: &RequestContext, _frame: &Frame, _column: &str)
            -> Result<ConnectedColumn, QueryError<InputError>>;
        fn read_parameter(_request: &RequestContext, _dtype: &str, _text: &str)
            -> Result<Scalar, QueryError<InputError>>;
        fn describe_inputs(_request: &RequestContext, _inputs: &Inputs)
            -> Result<Vec<InputDescription>, QueryError<InputError>>;
    }
}

impl SampleTables for RecoveringEngine {
    unused_operations! {
        fn generate_sample(_request: &RequestContext, _directory: &Path, _spec: SampleSpec)
            -> OperationResult<Vec<PathBuf>>;
        fn load_keys(_request: &RequestContext, _directory: &Path, _key: &str, _keys: u32)
            -> OperationResult<Table>;
    }
}

impl StoredTables for RecoveringEngine {
    unused_operations! {
        fn open_parquet(_request: &RequestContext, _directory: &Path)
            -> OperationResult<ParquetTable>;
        fn table_metadata(_request: &RequestContext, _table: TableRef<'_>)
            -> OperationResult<TableMetadata>;
        fn block(_request: &RequestContext, _table: TableRef<'_>, _offset: usize,
            _length: usize, _columns: &[String]) -> OperationResult<Block>;
    }
}

const PEER_FLAG: &str = "DAGEIST_TEST_GRAPH_RETIREMENT_PEER";
const PEER_TEST: &str = "graph::tests::recovery::a_peer_that_exits_after_admitting_a_question";
const PEER_QUESTION: &str = "2024-03-29";
const COLD_LAUNCH_LOG: &str = "DAGEIST_TEST_COLD_LAUNCH_LOG";
const COLD_MODE: &str = "DAGEIST_TEST_COLD_MODE";

fn read_control(input: &mut impl Read) -> WireControl {
    let mut bytes = [0; FRAME_HEADER_LEN];
    input.read_exact(&mut bytes).expect("a client frame header");
    let header = FrameHeader::decode(bytes).expect("a valid header");
    let mut payload = vec![0; header.payload_len()];
    input
        .read_exact(&mut payload)
        .expect("a client frame payload");
    WireControl::decode(&header.finish(payload).unwrap()).expect("a valid client control")
}

#[test]
#[ignore = "runs only as the owned retirement peer"]
fn a_peer_that_exits_after_admitting_a_question() {
    if std::env::var_os(PEER_FLAG).is_none() {
        return;
    }
    let mut input = std::io::stdin().lock();
    let opening = read_control(&mut input);
    let epoch = opening.epoch();
    let ControlBody::Hello(hello) = opening.into_body() else {
        panic!("the worker first receives Hello");
    };
    assert_eq!(hello.version, PROTOCOL_VERSION);
    let cold = std::env::var(COLD_MODE).ok();
    let no_work = |input: &mut dyn Read| {
        let mut byte = [0];
        if input.read(&mut byte).unwrap_or_default() != 0 {
            let log = PathBuf::from(std::env::var_os(COLD_LAUNCH_LOG).unwrap());
            fs::write(log.with_extension("unexpected-work"), byte).unwrap();
        }
    };
    if cold.is_some() {
        fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(std::env::var_os(COLD_LAUNCH_LOG).unwrap())
            .unwrap()
            .write_all(b"x")
            .unwrap();
        // The peer was launched and decoded only Hello.
        if cold.as_deref() == Some("silent") {
            no_work(&mut input);
            return;
        }
    }
    let compatibility = if cold.as_deref() == Some("incompatible") {
        let mut bytes = *hello.compatibility.as_bytes();
        bytes[0] ^= 1;
        dageist_engine_contract::wire::CompatibilityDigest::from_bytes(bytes)
    } else {
        hello.compatibility
    };
    let welcome = WireControl::new(
        epoch,
        None,
        ControlBody::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            compatibility,
            time_zone_policy: hello.time_zone_policy,
            capabilities: vec![Capability::Questions],
            build: BuildIdentity::from_bytes([1; 32]),
        }),
    )
    .unwrap()
    .encode()
    .unwrap();
    // Descriptor 3 is the supervisor's stdout pipe. The test harness prints on stderr.
    let mut output = fs::OpenOptions::new()
        .write(true)
        .open("/dev/fd/3")
        .unwrap();
    output.write_all(&welcome.header().encode()).unwrap();
    output.write_all(welcome.payload()).unwrap();
    output.flush().unwrap();
    if cold.is_some() {
        no_work(&mut input);
        return;
    }

    let operation = read_control(&mut input);
    assert_eq!(operation.epoch(), epoch);
    assert!(operation.request_id().is_some());
    let ControlBody::Request(request) = operation.into_body() else {
        panic!("the ready worker receives a request");
    };
    let WireOperation::AskBatch(queries) = request.operation else {
        panic!("the caller asks one question");
    };
    assert!(matches!(queries.as_slice(), [WireQuery::ReadDate { text }] if text == PEER_QUESTION));
    // Exit normally without replying to the admitted operation.
}

fn host_peer(root: &Path, script: String, extra: &[std::ffi::OsString]) -> WorkerLaunch {
    let mut arguments = vec!["-c".into(), script.into(), "controlled-host-peer".into()];
    arguments.extend_from_slice(extra);
    arguments.extend([
        std::env::current_exe().unwrap().into_os_string(),
        PEER_TEST.into(),
        "--exact".into(),
        "--ignored".into(),
        "--nocapture".into(),
    ]);
    WorkerLaunch {
        executable: PathBuf::from("/bin/sh"),
        arguments,
        environment: Vec::new(),
        spill_root: root.join("spill"),
        compatibility: dageist_catalog::compatibility_digest(),
        time_zone_policy: TimeZonePolicy::Validate,
    }
}

pub(crate) fn cold_launch(root: &Path, log: &Path, mode: &str) -> WorkerLaunch {
    let script = format!(
        r#"{PEER_FLAG}=1; {COLD_LAUNCH_LOG}="$1"; {COLD_MODE}="$2"; export {PEER_FLAG} {COLD_LAUNCH_LOG} {COLD_MODE}; shift 2; exec "$@" 3>&1 1>&2"#
    );
    host_peer(root, script, &[log.as_os_str().to_owned(), mode.into()])
}

/// The client's own failure an engine error carries, which only the host's tests look into.
pub(crate) fn worker_failure(error: &EngineError) -> Option<&WorkerFailure> {
    let source = error.source()?;
    source
        .downcast_ref::<WorkerFailure>()
        .or_else(|| source.downcast_ref::<Arc<WorkerFailure>>().map(Arc::as_ref))
}

fn retirement(root: &Path) -> EngineError {
    let script = format!(r#"{PEER_FLAG}=1 exec "$@" 3>&1 1>&2"#);
    let client =
        EngineClient::new(host_peer(root, script, &[])).expect("a supervisor for the owned peer");
    let ready = client
        .readiness(&RequestContext::new(
            Instant::now() + Duration::from_secs(10),
        ))
        .expect("the owned peer answers Hello");
    let answer = client.read_date(
        &RequestContext::new(Instant::now() + Duration::from_secs(10)),
        PEER_QUESTION,
    );
    client.shutdown().expect("the owned peer is reaped");
    let Err(QueryError::Engine(error)) = answer else {
        panic!("the owned peer exits with an admitted question");
    };
    let failure = worker_failure(&error).expect("the exact typed worker failure");
    assert_eq!(failure.retired_epoch(), Some(ready.epoch));
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::Exited { status, .. } if status.is_none_or(|status| status.success())
    ));
    error
}

/// Reuse the supervisor's actual invalidated-epoch marker for the retired handle owner.
pub(crate) fn retired_worker_failure(root: &Path) -> Arc<WorkerFailure> {
    let error = retirement(root);
    let failure = error
        .source()
        .unwrap()
        .downcast_ref::<Arc<WorkerFailure>>()
        .expect("the supervisor's opaque retirement marker");
    Arc::clone(failure)
}

pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    pub(crate) fn new() -> Self {
        let root = folder();
        fs::create_dir(&root).expect("the test owns a fresh folder");
        Self(root)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn graph_edit(session: &mut Session, edit: Edit) -> Option<NodeId> {
    session
        .edit_graph(session.graph_revision(), &edit)
        .expect("the current graph revision")
        .expect("the fixture edit is valid")
}

fn fixture_graph(root: &Path) -> (Session, [NodeId; 3]) {
    let mut session = Session::new(1);
    let mut add = |kind, follows| {
        graph_edit(
            &mut session,
            Edit::Add {
                id: NodeId::mint(),
                kind,
                follows,
                name: None,
            },
        )
        .expect("added node")
    };
    let source = add(Kind::Source, None);
    let upstream = add(Kind::Transform, Some(source.clone()));
    let downstream = add(Kind::Transform, Some(upstream.clone()));
    let path = root.join("source.csv");
    fs::write(&path, "value\n1\n2\n3\n").expect("test-owned CSV");
    graph_edit(
        &mut session,
        Edit::SetFile {
            node: source.clone(),
            file: Some(File {
                path: path.to_str().unwrap().to_owned(),
                format: Format::Csv,
            }),
        },
    );
    for node in [&upstream, &downstream] {
        let revision = session.document(node).expect("a transform").1;
        let document = super::Document::read(
            &json!({
                "version": 1,
                "steps": [{
                    "id": "step",
                    "call": { "entry": "LazyFrame.reverse", "arguments": {} },
                }],
            })
            .to_string(),
            TimeZonePolicy::Validate,
        )
        .expect("one well-formed step");
        session
            .edit_document(node, revision, |_| {
                Ok::<_, std::convert::Infallible>(document)
            })
            .expect("the current document revision")
            .expect("the valid document edit");
    }
    (session, [source, upstream, downstream])
}

pub(crate) fn saved_files(root: &Path) -> Vec<(String, Vec<u8>)> {
    git(root, &["ls-files", "-z"])
        .split_terminator('\0')
        .map(|path| (path.to_owned(), fs::read(root.join(path)).unwrap()))
        .collect()
}

#[test]
fn an_interrupted_graph_walk_retries_from_its_saved_source() {
    let scratch = Scratch::new();
    let engine = Arc::new(RecoveringEngine::new(Some(retirement(&scratch.0))));
    let (session, nodes) = fixture_graph(&scratch.0);
    let store = scratch.0.join("workspace");
    let saved = session.saved();
    let kept = dageist::workspace::Workspace::create(
        &store,
        &saved,
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .expect("the test workspace is saved");
    let head = git(&store, &["rev-parse", "HEAD"]);
    let files = saved_files(&store);
    assert!(!files.is_empty());
    let workspace = Workspace::kept(session.clone(), kept, engine.clone());

    let result = graph_view(&workspace);
    let after = workspace.snapshot();
    assert_eq!(after.saved(), saved);
    assert_eq!(after.graph_revision(), session.graph_revision());
    assert_eq!(after.layout_revision(), session.layout_revision());
    for node in &nodes[1..] {
        assert_eq!(after.document(node), session.document(node));
    }
    assert_eq!(git(&store, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&store, &["status", "--porcelain"]), "");
    assert_eq!(saved_files(&store), files);

    let graph =
        serde_json::to_value(result.expect("the retired graph walk restarts from its source"))
            .expect("the graph view");
    assert_eq!(graph["revision"], session.graph_revision());
    assert_eq!(graph["layoutRevision"], session.layout_revision());
    let viewed = graph["nodes"].as_array().expect("the graph's nodes");
    assert_eq!(viewed.len(), nodes.len());
    for (view, expected) in viewed.iter().zip(nodes) {
        assert_eq!(view["id"], expected.as_str());
        assert_eq!(view["problems"], json!([]));
        assert_eq!(
            view["columns"],
            json!([{ "name": "value", "dtype": "Int64" }])
        );
    }
    let state = engine.state.lock().unwrap();
    assert_eq!(
        state.operations,
        [
            Operation::Scan(0),
            Operation::Plan(0),
            Operation::Scan(1),
            Operation::Plan(1),
            Operation::Plan(1),
        ]
    );
    let [first, retry] = state.scans.as_slice() else {
        panic!("there is one source scan per walk attempt");
    };
    assert_eq!(
        first, retry,
        "the retry retains the graph request and deadline"
    );
    drop(state);
    workspace.close().expect("the recovered workspace closes");
}

const SINGLE_EXECUTOR_PEER: &str = "DAGEIST_TEST_NATIVE_SINGLE_EXECUTOR";
const NATIVE_SCHEDULING_TEST: &str =
    "graph::tests::recovery::a_native_engine_command_leaves_a_single_executor_worker_available";

#[test]
fn a_native_engine_command_leaves_a_single_executor_worker_available() {
    if std::env::var_os(SINGLE_EXECUTOR_PEER).is_some() {
        assert_single_executor_progress();
        return;
    }

    // Isolate Tauri's process-global runtime so other tests cannot initialize it first.
    let mut child = Command::new(std::env::current_exe().expect("the host test executable"))
        .args(["--exact", NATIVE_SCHEDULING_TEST, "--nocapture"])
        .env(SINGLE_EXECUTOR_PEER, "1")
        .env("TOKIO_WORKER_THREADS", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the isolated Tauri test");
    let limit = Instant::now() + Duration::from_secs(25);
    loop {
        if child
            .try_wait()
            .expect("check the isolated Tauri test")
            .is_some()
        {
            break;
        }
        if Instant::now() >= limit {
            child.kill().expect("terminate the timed-out Tauri test");
            child.wait().expect("reap the timed-out Tauri test");
            panic!("the isolated Tauri test did not finish");
        }
        thread::sleep(Duration::from_millis(10));
    }
    let reply = child
        .wait_with_output()
        .expect("the isolated Tauri test output");
    assert!(
        reply.status.success(),
        "the single-worker Tauri control failed:\n{}\n{}",
        String::from_utf8_lossy(&reply.stdout),
        String::from_utf8_lossy(&reply.stderr),
    );
    assert!(String::from_utf8_lossy(&reply.stdout).contains("1 passed; 0 failed"));
}

fn assert_single_executor_progress() {
    let scratch = Scratch::new();
    let (session, nodes) = fixture_graph(&scratch.0);
    let (started, engine_entered) = mpsc::sync_channel(1);
    let (release, engine_release) = mpsc::channel();
    let engine = Arc::new(RecoveringEngine::preparing_rows());
    engine.state.lock().unwrap().before_scan = Some(Box::new(move || {
        started
            .send(())
            .expect("report that the actual scan has entered");
        engine_release
            .recv_timeout(Duration::from_secs(10))
            .expect("release the held scan");
    }));
    let command =
        thread::spawn(move || super::invoke(Workspace::of(session, engine), "graph", json!({})));
    engine_entered
        .recv_timeout(Duration::from_secs(5))
        .expect("the native graph command reached its engine");

    let (report_progress, progress) = mpsc::sync_channel(1);
    let probe = tauri::async_runtime::spawn(async move {
        report_progress
            .send(())
            .expect("the executor progress witness");
    });
    let before_release = progress.recv_timeout(Duration::from_secs(2));
    release.send(()).expect("release the graph scan");
    let graph = command
        .join()
        .expect("join the actual graph command")
        .expect("the native IPC graph reply");
    tauri::async_runtime::block_on(probe).expect("the unrelated async task finished");
    assert_eq!(
        graph["nodes"].as_array().expect("the graph nodes").len(),
        nodes.len()
    );
    assert_eq!(graph["nodes"][0]["id"], nodes[0].as_str());
    assert!(
        before_release.is_ok(),
        "an unrelated Tauri executor task could not progress while the engine call was held"
    );
}
