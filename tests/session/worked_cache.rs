//! Graph results are reused across exact snapshots, only while their inputs and engine match.

use dageist_engine_contract::{
    DocumentRuns, FrameCaching, FrameColumns, FrameRows, FrameScans, InputReads, Previews,
};
use std::fs::{self, FileTimes};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dageist::WorkedCache;
use dageist_editor::document::{Outcome, Start, Writer};
use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, QuestionContext, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::{
    Call, ColumnDescription, ConnectedColumn, DocumentDtype, DocumentExecution, DocumentGate,
    DocumentMode, Dtype, EngineContext, EngineError, FileFormat, Frame as EngineFrame, FrameCache,
    FrameCacheGeneration, InputDescription, InputError, Inputs, LiteralValue, NamedArgument,
    OperationResult, ParkedFrame, Preview, Scalar, StepDecision, StepId, TimeZonePolicy, Value,
    WalkTurn,
};
use dageist_graph::{InputKind, InputName, Parameter, ParameterName, Reference, Slot};

use super::{Edit, File, Format, InProcessEngine, Kind, NodeId, RequestContext, Session};
use super::{WorkingRows, edit, set_steps};

#[derive(Debug, PartialEq, Eq)]
enum Observed {
    Scan(usize, PathBuf),
    Read(usize, PathBuf),
    SchemaResolution(usize),
    Literal(usize, LiteralValue),
    DirectoryExchange(Vec<String>),
}

struct TestEngine {
    backends: [InProcessEngine; 2],
    generation: AtomicUsize,
    observed: Mutex<Vec<Observed>>,
    cache_frames: bool,
    retire_on_restore: AtomicBool,
    retired_on_restore: AtomicBool,
    refuse_schema_resolution: AtomicBool,
    exchange: Mutex<Option<(ReadBoundary, DirectoryExchange)>>,
    scan_exchange: Mutex<Option<DisplacedDirectory>>,
}

impl TestEngine {
    fn new() -> Self {
        Self {
            backends: [InProcessEngine::new(), InProcessEngine::new()],
            generation: AtomicUsize::new(0),
            observed: Mutex::default(),
            cache_frames: true,
            retire_on_restore: AtomicBool::new(false),
            retired_on_restore: AtomicBool::new(false),
            refuse_schema_resolution: AtomicBool::new(false),
            exchange: Mutex::default(),
            scan_exchange: Mutex::default(),
        }
    }

    fn generation(&self) -> usize {
        self.generation.load(Ordering::Acquire)
    }

    fn native(&self) -> &InProcessEngine {
        &self.backends[self.generation()]
    }

    fn observe(&self, event: Observed) {
        self.observed.lock().unwrap().push(event);
    }

    fn take_observations(&self) -> Vec<Observed> {
        std::mem::take(&mut *self.observed.lock().unwrap())
    }

    fn replace_generation(&self) {
        self.generation.store(1, Ordering::Release);
    }

    fn native_cache(&self) -> &dyn FrameCache {
        self.native().frame_cache().unwrap()
    }

    fn displace_on(&self, boundary: ReadBoundary) -> Option<DisplacedDirectory> {
        let mut armed = self.exchange.lock().unwrap();
        let (wanted, _) = armed.as_ref()?;
        if *wanted != boundary {
            return None;
        }
        Some(armed.take().unwrap().1.displace())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadBoundary {
    Scan,
    SchemaResolution,
    ReadFile,
}

struct DirectoryExchange {
    source: PathBuf,
    replacement: PathBuf,
    displaced: PathBuf,
}

impl DirectoryExchange {
    fn new(scratch: &Scratch) -> Self {
        let source_directory = scratch.directory.join("original");
        let replacement = scratch.directory.join("replacement");
        fs::create_dir(&source_directory).unwrap();
        fs::create_dir(&replacement).unwrap();
        let source = source_directory.join("source.csv");
        fs::write(&source, "amount\n11\n22\n").unwrap();
        fs::write(replacement.join("source.csv"), "impostor\n73\n84\n").unwrap();
        Self {
            source,
            replacement,
            displaced: scratch.directory.join("displaced"),
        }
    }

    fn displace(self) -> DisplacedDirectory {
        let parent = self.source.parent().unwrap();
        fs::rename(parent, &self.displaced).unwrap();
        fs::rename(&self.replacement, parent).unwrap();
        DisplacedDirectory(self)
    }

    /// The exchange of [`new`](Self::new) with a Parquet file in each folder.
    fn parquet(scratch: &Scratch) -> Self {
        let exchange = Self::new(scratch);
        let source = exchange.source.with_file_name("source.parquet");
        fs::copy(super::corpus("orders.parquet"), &source).unwrap();
        fs::copy(
            super::corpus("customers.parquet"),
            exchange.replacement.join("source.parquet"),
        )
        .unwrap();
        Self { source, ..exchange }
    }
}

struct DisplacedDirectory(DirectoryExchange);

impl Drop for DisplacedDirectory {
    fn drop(&mut self) {
        let parent = self.0.source.parent().unwrap();
        fs::rename(parent, &self.0.replacement).unwrap();
        fs::rename(&self.0.displaced, parent).unwrap();
    }
}

macro_rules! delegate {
    ($(fn $name:ident($($argument:ident: $kind:ty),*) -> $result:ty;)*) => {
        $(fn $name(&self, $($argument: $kind),*) -> $result {
            self.native().$name($($argument),*)
        })*
    };
}

impl LocalPolarsQuestions for TestEngine {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        self.backends[0].time_zone_policy()
    }

    fn literal_dtype(
        &self,
        request: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        let generation = self.generation();
        let answer = self.backends[generation].literal_dtype(request, value)?;
        self.observe(Observed::Literal(generation, value.clone()));
        Ok(answer)
    }

    delegate! {
        fn cast_literal(request: &RequestContext, value: &LiteralValue, dtype: &DocumentDtype)
            -> Result<Scalar, QueryError<LiteralError>>;
        fn parse_date(request: &RequestContext, string: &str) -> Result<String, QueryError<DateParseError>>;
        fn check_pattern(request: &RequestContext, string: &str) -> Result<(), QueryError<PatternError>>;
        fn check_json_path(request: &RequestContext, string: &str) -> Result<(), QueryError<PatternError>>;
        fn pattern_groups(request: &RequestContext, string: &str) -> Result<Vec<String>, QueryError<PatternError>>;
        fn matching_names(request: &RequestContext, pattern: &str, names: &[String])
            -> Result<Vec<String>, QueryError<PatternError>>;
        fn check_duration(request: &RequestContext, string: &str, using: DurationUse, on: &TemporalDtype)
            -> Result<(), QueryError<DurationError>>;
        fn range_count(request: &RequestContext, range: &RangeRequest)
            -> Result<RangeCount, QueryError<RangeError>>;
    }
}

struct CountQuestions<'a, 'doc> {
    engine: &'a TestEngine,
    gate: &'a mut dyn DocumentGate<'doc>,
}

impl<'doc> DocumentGate<'doc> for CountQuestions<'_, 'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        self.gate.decide(WalkTurn {
            questions: QuestionContext::new(self.engine, turn.questions.request),
            ..turn
        })
    }
}

impl FrameCaching for TestEngine {
    fn frame_cache(&self) -> Option<&dyn FrameCache> {
        if self.cache_frames { Some(self) } else { None }
    }
}

impl FrameScans for TestEngine {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<EngineFrame> {
        let generation = self.generation();
        let exchange = self.displace_on(ReadBoundary::Scan);
        let frame = self.backends[generation].scan(request, path, format)?;
        self.observe(Observed::Scan(generation, path.to_owned()));
        if exchange.is_some() {
            *self.scan_exchange.lock().unwrap() = exchange;
        }
        Ok(frame)
    }

    fn read_file(
        &self,
        request: &RequestContext,
        reader: &Call,
        file: &Path,
    ) -> OperationResult<EngineFrame> {
        let generation = self.generation();
        let exchange = self.displace_on(ReadBoundary::ReadFile);
        let frame = self.backends[generation].read_file(request, reader, file)?;
        self.observe(Observed::Read(generation, file.to_owned()));
        if exchange.is_some() {
            // The frame holds the file that it opened while the folder was displaced.
            let columns = self.backends[generation].columns(request, &frame)?;
            self.observe(Observed::DirectoryExchange(
                columns
                    .iter()
                    .map(|column| column.name().to_owned())
                    .collect(),
            ));
        }
        drop(exchange);
        Ok(frame)
    }

    fn empty_frame(&self, request: &RequestContext) -> OperationResult<EngineFrame> {
        self.native().empty_frame(request)
    }
}

impl FrameColumns for TestEngine {
    fn columns(
        &self,
        request: &RequestContext,
        frame: &EngineFrame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        let exchange = self.scan_exchange.lock().unwrap().take();
        let columns = self.native().columns(request, frame)?;
        if exchange.is_some() {
            self.observe(Observed::DirectoryExchange(
                columns
                    .iter()
                    .map(|column| column.name().to_owned())
                    .collect(),
            ));
        }
        drop(exchange);
        Ok(columns)
    }
}

impl FrameRows for TestEngine {
    delegate! {
        fn working_rows(request: &RequestContext, frame: &EngineFrame, rows: usize, stop: &dyn Fn() -> bool)
            -> OperationResult<Option<WorkingRows>>;
    }
}

impl DocumentRuns for TestEngine {
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        let generation = self.generation();
        if let DocumentMode::SchemaResolution { stop, .. } = &mode {
            self.observe(Observed::SchemaResolution(generation));
            if self.refuse_schema_resolution.swap(false, Ordering::AcqRel) {
                return Err(QueryError::Engine(EngineError::cancelled(
                    "building the changed plan",
                )));
            }
            if let Some(exchange) = self.displace_on(ReadBoundary::SchemaResolution) {
                // Resolve this lazy plan from the configured path during the
                // exchange, independent of the warmed frame's schema arena.
                let source = self
                    .native()
                    .scan(request, &exchange.0.source, FileFormat::Csv)?;
                let planned = self.native().execute_document(
                    request,
                    inputs,
                    DocumentMode::SchemaResolution {
                        source: &source,
                        stop: *stop,
                    },
                    steps,
                    &mut CountQuestions { engine: self, gate },
                )?;
                let Some(DocumentExecution::Report { source, .. }) = &planned else {
                    panic!("the substituted input was evaluated as a real plan");
                };
                self.observe(Observed::DirectoryExchange(
                    source
                        .columns()
                        .iter()
                        .map(|column| column.name().to_owned())
                        .collect(),
                ));
                return Ok(planned);
            }
        }
        self.backends[generation].execute_document(
            request,
            inputs,
            mode,
            steps,
            &mut CountQuestions { engine: self, gate },
        )
    }
}

impl Previews for TestEngine {
    delegate! {
        fn render_preview(request: &RequestContext, rows: &WorkingRows) -> OperationResult<Preview>;
    }
}

impl InputReads for TestEngine {
    delegate! {
        fn read_column(request: &RequestContext, frame: &EngineFrame, column: &str)
            -> Result<ConnectedColumn, QueryError<InputError>>;
        fn parse_parameter(request: &RequestContext, dtype: &str, string: &str) -> Result<Scalar, QueryError<InputError>>;
        fn describe_inputs(request: &RequestContext, inputs: &Inputs) -> Result<Vec<InputDescription>, QueryError<InputError>>;
    }
}

impl FrameCache for TestEngine {
    fn current_generation(&self) -> Option<FrameCacheGeneration> {
        self.native_cache().current_generation()
    }

    fn park_frame(
        &self,
        generation: &FrameCacheGeneration,
        frame: &EngineFrame,
    ) -> Option<ParkedFrame> {
        self.native_cache().park_frame(generation, frame)
    }

    fn restore_frame(
        &self,
        generation: &FrameCacheGeneration,
        parked: &ParkedFrame,
    ) -> Option<EngineFrame> {
        let frame = self.native_cache().restore_frame(generation, parked)?;
        if self.retire_on_restore.swap(false, Ordering::AcqRel) {
            self.retired_on_restore.store(true, Ordering::Release);
            self.replace_generation();
        }
        Some(frame)
    }

    fn with_current_generation(
        &self,
        generation: &FrameCacheGeneration,
        publish: &mut dyn FnMut(),
    ) -> Result<bool, EngineError> {
        if self.retired_on_restore.load(Ordering::Acquire)
            && self.backends[0]
                .frame_cache()
                .unwrap()
                .current_generation()
                .as_ref()
                == Some(generation)
        {
            return Err(EngineError::request(
                "checking generation",
                "retired after restore",
            ));
        }
        self.native_cache()
            .with_current_generation(generation, publish)
    }
}

struct Fixture {
    directory: Scratch,
    session: Session,
    changed: NodeId,
    unrelated: NodeId,
    cache: WorkedCache,
}

impl Fixture {
    fn new() -> Self {
        let directory = Scratch::new();
        let changed = directory.file("changed");
        let unrelated = directory.file("unrelated");
        fs::write(&changed, "amount\n11\n22\n").unwrap();
        fs::write(&unrelated, "amount\n88\n99\n").unwrap();

        let mut session = Session::new(19);
        let changed = add_filter(&mut session, &changed);
        let unrelated = add_filter(&mut session, &unrelated);
        Self {
            directory,
            session,
            changed,
            unrelated,
            cache: WorkedCache::default(),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.file(name)
    }

    fn replace_source(&self) {
        let changed = self.file("changed");
        let before = fs::metadata(&changed).unwrap();
        let staged = self.file("staged");
        fs::write(&staged, "amount\n31\n42\n").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&staged)
            .unwrap()
            .set_times(FileTimes::new().set_modified(before.modified().unwrap()))
            .unwrap();
        fs::rename(staged, &changed).unwrap();
        let after = fs::metadata(changed).unwrap();
        assert_eq!(before.len(), after.len());
        assert_eq!(before.modified().unwrap(), after.modified().unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_ne!(before.ino(), after.ino());
        }
    }

    fn result(&self, engine: &TestEngine, expected: &[&str]) -> EngineFrame {
        let snapshot = self.session.clone();
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let (worked, mut stage) = snapshot
            .work_out_cached(EngineContext::new(engine, &request), &self.cache)
            .unwrap();
        assert!(stage.revalidate_files());
        self.cache.publish(&mut stage, engine);
        let changed = assert_output(&worked, engine, &request, &self.changed, expected);
        assert_output(&worked, engine, &request, &self.unrelated, &["88", "99"]);
        changed
    }

    fn assert_cold_walk(&self, engine: &TestEngine, generation: usize) {
        let observed = engine.take_observations();
        assert_eq!(
            scans(&observed),
            [
                (generation, self.file("changed").as_path()),
                (generation, self.file("unrelated").as_path())
            ],
        );
        assert_eq!(plans(&observed), [generation, generation]);
        assert!(observed.contains(&Observed::Literal(generation, LiteralValue::Integer(15))));
    }
}

struct Scratch {
    directory: PathBuf,
    _fixture: MutexGuard<'static, ()>,
}

impl Scratch {
    fn new() -> Self {
        // Another fixture's directory creation or removal is real namespace
        // activity during a read. Keep these controls on independent schedules.
        static FIXTURE: Mutex<()> = Mutex::new(());
        let fixture = FIXTURE.lock().unwrap_or_else(PoisonError::into_inner);
        let executable = std::env::current_exe().unwrap();
        let directory = executable
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap()
            .join(format!("dageist-worked-{}", NodeId::mint()));
        fs::create_dir(&directory).unwrap();
        Self {
            directory,
            _fixture: fixture,
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.join(format!("{name}.csv"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn add_source(session: &mut Session, path: &Path) -> NodeId {
    let source = edit(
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
        Edit::SetFile {
            node: source.clone(),
            file: Some(File {
                path: path.to_str().unwrap().to_owned(),
                format: Format::Csv,
            }),
        },
    );
    source
}

fn add_filter(session: &mut Session, path: &Path) -> NodeId {
    let source = add_source(session, path);
    let transform = edit(
        session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: Some(source),
            name: None,
        },
    )
    .unwrap();
    set_filter(session, &transform, 15);
    transform
}

fn set_filter(session: &mut Session, transform: &NodeId, floor: i64) {
    set_filter_column(session, transform, "amount", floor);
}

fn set_filter_column(session: &mut Session, transform: &NodeId, column: &str, floor: i64) {
    let document = r#"{"version":1,"steps":[{"id":"floor","call":{
      "entry":"LazyFrame.filter","arguments":{"predicates":{"list":[{"expression":{
        "root":{"entry":"polars.col","arguments":{"name":{"columns":["amount"]}}},
        "methods":[{"entry":"Expr.ge","arguments":{"other":{"expression":{
          "root":{"entry":"polars.lit","arguments":{"value":{"integer":FLOOR}}},"methods":[]
        }}}}]
      }}]}}
    }}]}"#
        .replace("amount", column)
        .replace("FLOOR", &floor.to_string());
    set_steps(session, transform, &document);
}

fn assert_output(
    workings: &dageist::Workings,
    engine: &TestEngine,
    request: &RequestContext,
    node: &NodeId,
    expected: &[&str],
) -> EngineFrame {
    let worked = workings.node(node).unwrap();
    assert!(worked.problems.is_empty(), "{:?}", worked.problems);
    let columns = worked.columns.as_ref().unwrap();
    assert_eq!(columns.len(), 1);
    assert_eq!(columns[0].name(), "amount");
    assert_eq!(columns[0].dtype(), "Int64");
    let report = worked.report.as_ref().unwrap();
    let [step] = report.steps() else {
        panic!("the filter has exactly one report");
    };
    assert_eq!(step.id().as_str(), "floor");
    assert!(matches!(step.outcome(), Outcome::Valid { .. }));
    let frame = report.output().unwrap();
    let rows = engine
        .working_rows(request, &frame, 10, &|| false)
        .unwrap()
        .unwrap();
    let preview = engine.render_preview(request, &rows).unwrap();
    let rows: Vec<_> = preview
        .rows()
        .iter()
        .map(|row| {
            assert_eq!(row.len(), 1);
            row[0].as_deref().unwrap()
        })
        .collect();
    assert_eq!(rows, expected);
    frame
}

fn scans(observed: &[Observed]) -> Vec<(usize, &Path)> {
    let mut scans: Vec<_> = observed
        .iter()
        .filter_map(|event| match event {
            Observed::Scan(generation, path) => Some((*generation, path.as_path())),
            _ => None,
        })
        .collect();
    scans.sort_unstable();
    scans
}

fn plans(observed: &[Observed]) -> Vec<usize> {
    observed
        .iter()
        .filter_map(|event| match event {
            Observed::SchemaResolution(generation) => Some(*generation),
            _ => None,
        })
        .collect()
}

#[test]
fn equal_document_content_reuses_work_even_as_revisions_advance() {
    let mut fixture = Fixture::new();
    let engine = TestEngine::new();
    fixture.result(&engine, &["22"]);
    fixture.assert_cold_walk(&engine, 0);

    let original = fixture.session.saved();
    let original_revision = fixture.session.document(&fixture.changed).unwrap().1;
    set_filter(&mut fixture.session, &fixture.changed, 15);
    assert_eq!(fixture.session.saved(), original);
    assert_eq!(
        fixture.session.document(&fixture.changed).unwrap().1,
        original_revision + 1
    );
    fixture.result(&engine, &["22"]);
    assert_eq!(
        engine.take_observations(),
        [],
        "equal content reuses both scans and plans without asking the editor again"
    );

    set_filter(&mut fixture.session, &fixture.changed, 10);
    fixture.result(&engine, &["11", "22"]);
    let changed = engine.take_observations();
    assert!(scans(&changed).is_empty());
    assert_eq!(plans(&changed), [0]);
    assert!(changed.contains(&Observed::Literal(0, LiteralValue::Integer(10))));

    set_filter(&mut fixture.session, &fixture.changed, 15);
    assert_eq!(fixture.session.saved(), original);
    assert_eq!(
        fixture.session.document(&fixture.changed).unwrap().1,
        original_revision + 3
    );
    fixture.result(&engine, &["22"]);
    assert_eq!(
        engine.take_observations(),
        [],
        "the first content still hits"
    );

    set_filter(&mut fixture.session, &fixture.changed, 10);
    fixture.result(&engine, &["11", "22"]);
    assert_eq!(
        engine.take_observations(),
        [],
        "the other content still hits"
    );
}

/// The writer of `path` in the query of `transform`, or no writer for `None`.
fn set_writer(session: &mut Session, transform: &NodeId, path: Option<&str>) {
    let writer = path.map(|path| {
        Writer::new(
            StepId::new("sink_parquet").unwrap(),
            Call::from_parts(
                "LazyFrame.sink_parquet",
                vec![NamedArgument::new("path", Value::Path(path.to_owned()))],
            ),
        )
        .unwrap()
    });
    let revision = session.document(transform).unwrap().1;
    session
        .edit_document(transform, revision, |document| document.with_writer(writer))
        .unwrap()
        .unwrap();
}

#[test]
fn an_edit_of_the_writer_alone_keeps_the_work_and_judges_the_writer_again() {
    let mut fixture = Fixture::new();
    let engine = TestEngine::new();
    fixture.result(&engine, &["22"]);
    fixture.assert_cold_walk(&engine, 0);

    let changed = fixture.changed.clone();
    for path in [Some("/out.parquet"), Some("/other.parquet"), None] {
        set_writer(&mut fixture.session, &changed, path);
        fixture.result(&engine, &["22"]);
        assert_eq!(
            engine.take_observations(),
            [],
            "{path:?} reads no file and resolves no schema"
        );
    }

    // A writer that a rule refuses is reported on the kept work too, and the work stays.
    set_writer(&mut fixture.session, &changed, Some("../out.parquet"));
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (worked, _) = fixture
        .session
        .work_out_cached(EngineContext::new(&engine, &request), &fixture.cache)
        .unwrap();
    let worked = worked.node(&changed).unwrap();
    assert!(
        matches!(
            worked.problems.as_slice(),
            [dageist::Problem::WriterRefused(refusal)]
                if refusal.location().is_of_writer()
        ),
        "{:?}",
        worked.problems
    );
    assert!(worked.columns.is_some() && worked.report.is_some());
    assert_eq!(engine.take_observations(), []);
}

#[test]
fn replacing_a_source_at_the_same_path_rebuilds_only_its_dependents() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    fixture.result(&engine, &["22"]);
    fixture.assert_cold_walk(&engine, 0);

    let saved = fixture.session.saved();
    let graph_revision = fixture.session.graph_revision();
    let revision = fixture.session.document(&fixture.changed).unwrap().1;
    fixture.replace_source();
    assert_eq!(fixture.session.saved(), saved);
    assert_eq!(fixture.session.graph_revision(), graph_revision);
    assert_eq!(
        fixture.session.document(&fixture.changed).unwrap().1,
        revision
    );
    fixture.result(&engine, &["31", "42"]);
    let rebuilt = engine.take_observations();
    assert_eq!(scans(&rebuilt), [(0, fixture.file("changed").as_path())]);
    assert_eq!(plans(&rebuilt), [0]);
    assert!(rebuilt.contains(&Observed::Literal(0, LiteralValue::Integer(15))));
}

#[test]
fn editing_a_source_without_changing_size_or_mtime_rebuilds_only_its_dependents() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    fixture.result(&engine, &["22"]);
    fixture.assert_cold_walk(&engine, 0);

    let path = fixture.file("changed");
    let before = path.metadata().unwrap();
    let modified = before.modified().unwrap();
    fs::write(&path, "amount\n31\n42\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(modified))
        .unwrap();
    let after = path.metadata().unwrap();
    assert_eq!(after.len(), before.len());
    assert_eq!(after.modified().unwrap(), modified);

    fixture.result(&engine, &["31", "42"]);
    let rebuilt = engine.take_observations();
    assert_eq!(scans(&rebuilt), [(0, path.as_path())]);
    assert_eq!(plans(&rebuilt), [0]);
}

#[cfg(windows)]
#[test]
fn only_drive_spellings_that_name_the_native_scan_can_reuse_work() {
    let scratch = Scratch::new();
    let verbatim = scratch.file("source");
    let verbatim_only = verbatim.with_file_name("source.csv ");
    fs::write(&verbatim, "amount\n11\n22\n").unwrap();
    fs::write(&verbatim_only, "amount\n33\n44\n").unwrap();
    let drive = Path::new(verbatim.to_str().unwrap().strip_prefix(r"\\?\").unwrap());

    for (path, reusable) in [
        (drive, true),
        (verbatim.as_path(), true),
        (verbatim_only.as_path(), false),
    ] {
        let mut session = Session::new(1);
        let transform = add_filter(&mut session, path);
        let cache = WorkedCache::default();
        let engine = TestEngine::new();
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context =
            EngineContext::<dyn dageist_engine_contract::GraphEngine>::new(&engine, &request);

        let (worked, mut stage) = session.work_out_cached(context, &cache).unwrap();
        assert_output(&worked, &engine, &request, &transform, &["22"]);
        assert_eq!(scans(&engine.take_observations()), [(0, path)]);
        assert!(stage.revalidate_files());
        cache.publish(&mut stage, &engine);

        let (worked, _) = session.work_out_cached(context, &cache).unwrap();
        assert_output(&worked, &engine, &request, &transform, &["22"]);
        let observed = engine.take_observations();
        if reusable {
            assert!(scans(&observed).is_empty(), "a warm scan of {path:?}");
        } else {
            assert_eq!(scans(&observed), [(0, path)]);
        }
    }
}

#[test]
fn replacing_an_engine_generation_cannot_restore_its_worked_handles() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    let first = fixture.result(&engine, &["22"]);
    fixture.assert_cold_walk(&engine, 0);

    let other = TestEngine::new();
    assert!(other.native().frame_native(&first).is_err());
    let independent = fixture.result(&other, &["22"]);
    assert!(other.native().frame_native(&independent).is_ok());
    fixture.assert_cold_walk(&other, 0);

    engine.replace_generation();
    assert!(engine.native().frame_native(&first).is_err());
    let current = fixture.result(&engine, &["22"]);
    assert!(engine.native().frame_native(&current).is_ok());
    fixture.assert_cold_walk(&engine, 1);
    assert!(engine.backends[0].frame_native(&current).is_err());
}

#[test]
fn an_engine_without_parking_uses_the_same_cold_walk() {
    let fixture = Fixture::new();
    let engine = TestEngine {
        cache_frames: false,
        ..TestEngine::new()
    };
    for _ in 0..2 {
        fixture.result(&engine, &["22"]);
        fixture.assert_cold_walk(&engine, 0);
    }
}

#[test]
fn large_regular_source_reuses_work_and_observes_a_new_modification_time() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    let path = fixture.file("changed");
    let suffix = "00\n".repeat(25_000);
    fs::write(&path, format!("amount\n11\n22\n{suffix}")).unwrap();
    assert!(path.metadata().unwrap().len() > 64 * 1024);
    fixture.result(&engine, &["22"]);
    fixture.assert_cold_walk(&engine, 0);
    fixture.result(&engine, &["22"]);
    assert!(engine.take_observations().is_empty());

    let before = path.metadata().unwrap();
    fs::write(&path, format!("amount\n11\n33\n{suffix}")).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(
            FileTimes::new()
                .set_modified(before.modified().unwrap() + std::time::Duration::from_secs(2)),
        )
        .unwrap();
    assert_eq!(path.metadata().unwrap().len(), before.len());
    fixture.result(&engine, &["33"]);
    let observed = engine.take_observations();
    assert_eq!(scans(&observed), [(0, path.as_path())]);
    assert_eq!(plans(&observed), [0]);
}

#[test]
fn a_source_changed_after_work_cannot_publish_that_stage() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (_, mut stage) = fixture
        .session
        .work_out_cached(EngineContext::new(&engine, &request), &fixture.cache)
        .unwrap();
    fixture.assert_cold_walk(&engine, 0);
    fixture.replace_source();
    assert!(!stage.revalidate_files());
    fixture.cache.publish(&mut stage, &engine);

    fixture.result(&engine, &["31", "42"]);
    fixture.assert_cold_walk(&engine, 0);
}

#[test]
fn creating_and_renaming_an_unrelated_sibling_keeps_source_work_current() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (_, mut stage) = fixture
        .session
        .work_out_cached(EngineContext::new(&engine, &request), &fixture.cache)
        .unwrap();
    fixture.assert_cold_walk(&engine, 0);
    let sibling = fixture.file("sibling");
    fs::write(&sibling, "unrelated content").unwrap();
    fs::rename(sibling, fixture.file("moved")).unwrap();
    assert!(stage.revalidate_files());
    fixture.cache.publish(&mut stage, &engine);

    fixture.result(&engine, &["22"]);
    assert!(engine.take_observations().is_empty());
}

#[test]
fn a_transient_directory_exchange_cannot_publish_substituted_scan_columns() {
    assert_transient_directory_exchange(ReadBoundary::Scan);
}

#[test]
fn a_transient_directory_exchange_cannot_publish_a_schema_resolution_over_a_warm_source() {
    assert_transient_directory_exchange(ReadBoundary::SchemaResolution);
}

fn assert_transient_directory_exchange(boundary: ReadBoundary) {
    let scratch = Scratch::new();
    let exchange = DirectoryExchange::new(&scratch);
    let path = exchange.source.clone();
    let version = || {
        let file = path.metadata().unwrap();
        let version = (fs::read(&path).unwrap(), file.modified().unwrap());
        #[cfg(unix)]
        let version = {
            use std::os::unix::fs::MetadataExt;
            let parent = path.parent().unwrap().metadata().unwrap();
            (
                version,
                parent.dev(),
                parent.ino(),
                file.dev(),
                file.ino(),
                file.ctime(),
                file.ctime_nsec(),
            )
        };
        version
    };
    let original = version();
    let mut session = Session::new(1);
    let source = add_source(&mut session, &path);
    let transform = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            name: None,
            kind: Kind::Transform,
            follows: Some(source.clone()),
        },
    )
    .unwrap();
    let set_head = |session: &mut Session, length: usize| {
        let document = r#"{"version":1,"steps":[{"id":"take","call":{
          "entry":"LazyFrame.head","arguments":{"n":{"integer":LENGTH}}
        }}]}"#
            .replace("LENGTH", &length.to_string());
        set_steps(session, &transform, &document);
    };
    let cache = WorkedCache::default();
    let engine = TestEngine::new();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::<dyn dageist_engine_contract::GraphEngine>::new(&engine, &request);
    if boundary == ReadBoundary::SchemaResolution {
        set_head(&mut session, 1);
        let (_, mut stage) = session.work_out_cached(context, &cache).unwrap();
        assert!(stage.revalidate_files());
        cache.publish(&mut stage, &engine);
        engine.take_observations();
    }
    set_head(&mut session, 2);
    *engine.exchange.lock().unwrap() = Some((boundary, exchange));
    let (worked, mut stage) = session.work_out_cached(context, &cache).unwrap();
    assert_eq!(
        version(),
        original,
        "the directory and input file were restored"
    );
    let observed = engine.take_observations();
    assert!(
        observed.contains(&Observed::DirectoryExchange(vec!["impostor".into()])),
        "the independent native file read saw the substituted directory"
    );

    let assert_result = |worked: &dageist::Workings| {
        let columns = worked.node(&source).unwrap().columns.as_ref().unwrap();
        assert_eq!(
            columns
                .iter()
                .map(ColumnDescription::name)
                .collect::<Vec<_>>(),
            ["amount"]
        );
        let planned = worked.node(&transform).unwrap();
        assert!(planned.problems.is_empty(), "{:?}", planned.problems);
        let report = planned.report.as_ref().unwrap();
        assert_eq!(
            report
                .source()
                .columns()
                .iter()
                .map(|column| column.name())
                .collect::<Vec<_>>(),
            ["amount"]
        );
        let frame = report.output().unwrap();
        let rows = engine
            .working_rows(&request, &frame, 10, &|| false)
            .unwrap()
            .unwrap();
        let preview = engine.render_preview(&request, &rows).unwrap();
        assert_eq!(
            preview.rows(),
            &[vec![Some("11".into())], vec![Some("22".into())]]
        );
    };
    assert_result(&worked);
    assert!(stage.revalidate_files());
    cache.publish(&mut stage, &engine);

    let (next, mut next_stage) = session.work_out_cached(context, &cache).unwrap();
    assert_result(&next);
    assert!(next_stage.revalidate_files());
    cache.publish(&mut next_stage, &engine);
    engine.take_observations();
    let (warm, _) = session.work_out_cached(context, &cache).unwrap();
    assert_result(&warm);
    assert!(engine.take_observations().is_empty());
}

#[test]
fn concurrent_duplicate_stages_cannot_evict_reachable_results() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    let mut stages: Vec<_> = (0..3)
        .map(|_| {
            let request = RequestContext::within(std::time::Duration::from_secs(60));
            let (workings, stage) = fixture
                .session
                .work_out_cached(EngineContext::new(&engine, &request), &fixture.cache)
                .unwrap();
            assert_output(&workings, &engine, &request, &fixture.changed, &["22"]);
            fixture.assert_cold_walk(&engine, 0);
            stage
        })
        .collect();
    for stage in &mut stages {
        assert!(stage.revalidate_files());
        fixture.cache.publish(stage, &engine);
    }
    fixture.result(&engine, &["22"]);
    assert!(engine.take_observations().is_empty());
}

#[test]
fn earlier_file_validations_cannot_displace_a_later_published_observation() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    let stage = |expected: &[&str]| {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let (worked, mut stage) = fixture
            .session
            .work_out_cached(EngineContext::new(&engine, &request), &fixture.cache)
            .unwrap();
        assert_output(&worked, &engine, &request, &fixture.changed, expected);
        assert!(stage.revalidate_files());
        stage
    };
    let mut first = stage(&["22"]);
    fixture.replace_source();
    let mut second = stage(&["31", "42"]);

    fs::write(fixture.file("changed"), "amount\n51\n62\n").unwrap();
    let mut latest = stage(&["51", "62"]);
    fixture.cache.publish(&mut latest, &engine);
    // These earlier attempts already completed file revalidation before
    // arriving at the workspace's publication fence.
    fixture.cache.publish(&mut first, &engine);
    fixture.cache.publish(&mut second, &engine);
    engine.take_observations();
    fixture.result(&engine, &["51", "62"]);
    assert!(engine.take_observations().is_empty());
}

#[test]
fn retirement_after_a_warm_restore_prevents_returning_old_work() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    fixture.result(&engine, &["22"]);
    fixture.assert_cold_walk(&engine, 0);
    engine.retire_on_restore.store(true, Ordering::Release);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let result = fixture
        .session
        .work_out_cached(EngineContext::new(&engine, &request), &fixture.cache);
    let Err(failure) = result else {
        panic!("the generation retired after a real restore")
    };
    assert!(failure.is_invalid_request());
    assert!(failure.to_string().contains("retired after restore"));

    engine.take_observations();
    let fresh = fixture.result(&engine, &["22"]);
    assert!(engine.backends[0].frame_native(&fresh).is_err());
    fixture.assert_cold_walk(&engine, 1);
    fixture.result(&engine, &["22"]);
    assert!(engine.take_observations().is_empty());
}

#[test]
fn a_changed_consumer_keeps_operational_failure_and_rule_refusal_distinct() {
    let mut fixture = Fixture::new();
    let engine = TestEngine::new();
    fixture.result(&engine, &["22"]);
    fixture.assert_cold_walk(&engine, 0);
    set_filter_column(&mut fixture.session, &fixture.changed, "missing", 15);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::<dyn dageist_engine_contract::GraphEngine>::new(&engine, &request);
    engine
        .refuse_schema_resolution
        .store(true, Ordering::Release);
    let Err(failure) = fixture.session.work_out_cached(context, &fixture.cache) else {
        panic!("the changed consumer attempted the injected fresh plan");
    };
    assert!(failure.is_cancelled());
    let failed = engine.take_observations();
    assert!(scans(&failed).is_empty());
    assert_eq!(plans(&failed), [0]);

    let (worked, mut stage) = fixture
        .session
        .work_out_cached(context, &fixture.cache)
        .unwrap();
    let refused = worked.node(&fixture.changed).unwrap();
    assert_eq!(refused.problems, [dageist::Problem::StepsStopped]);
    let refused = refused.report.as_ref().unwrap();
    assert!(refused.output().is_none());
    assert!(matches!(
        refused.steps()[0].outcome(),
        Outcome::Refused { .. }
    ));
    assert_output(
        &worked,
        &engine,
        &request,
        &fixture.unrelated,
        &["88", "99"],
    );
    assert!(stage.revalidate_files());
    fixture.cache.publish(&mut stage, &engine);
    let refused = engine.take_observations();
    assert!(scans(&refused).is_empty());
    assert_eq!(plans(&refused), [0]);
}

#[test]
fn targeted_work_warms_only_its_dependencies_for_the_full_walk() {
    let fixture = Fixture::new();
    let engine = TestEngine::new();
    let target = std::slice::from_ref(&fixture.changed);
    let (workings, mut stage) = fixture
        .session
        .work_out_targets_cached_until(
            dageist_engine_contract::EngineContext::new(
                &engine,
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
            target,
            &|| false,
            &fixture.cache,
        )
        .unwrap()
        .unwrap();
    assert!(workings.node(&fixture.unrelated).is_none());
    assert_output(
        &workings,
        &engine,
        &RequestContext::within(std::time::Duration::from_secs(60)),
        &fixture.changed,
        &["22"],
    );
    assert!(stage.revalidate_files());
    fixture.cache.publish(&mut stage, &engine);
    let targeted = engine.take_observations();
    assert_eq!(scans(&targeted), [(0, fixture.file("changed").as_path())]);
    assert_eq!(plans(&targeted), [0]);

    fixture.result(&engine, &["22"]);
    let remainder = engine.take_observations();
    assert_eq!(
        scans(&remainder),
        [(0, fixture.file("unrelated").as_path())]
    );
    assert_eq!(plans(&remainder), [0]);
    assert!(
        fixture
            .session
            .work_out_targets_cached_until(
                dageist_engine_contract::EngineContext::new(
                    &engine,
                    &dageist_engine_contract::RequestContext::within(
                        std::time::Duration::from_secs(60)
                    )
                ),
                target,
                &|| true,
                &fixture.cache,
            )
            .unwrap()
            .is_none()
    );
    assert!(engine.take_observations().is_empty());
}

#[test]
fn rewiring_a_named_table_or_editing_a_named_parameter_replans_only_their_consumer() {
    let mut fixture = Fixture::new();
    let engine = TestEngine::new();
    let first = fixture.file("lookup-first");
    let second = fixture.file("lookup-second");
    fs::write(&first, "amount,cost\n11,8\n22,20\n").unwrap();
    fs::write(&second, "amount,cost\n11,80\n22,200\n").unwrap();
    let first = add_source(&mut fixture.session, &first);
    let second = add_source(&mut fixture.session, &second);
    let parameters = edit(
        &mut fixture.session,
        Edit::Add {
            id: NodeId::mint(),
            name: None,
            kind: Kind::Parameters,
            follows: None,
        },
    )
    .unwrap();
    let parameter = ParameterName::new("floor").unwrap();
    let set_parameter = |session: &mut Session, value: &str| {
        edit(
            session,
            Edit::SetParameter {
                node: parameters.clone(),
                name: parameter.clone(),
                parameter: Parameter {
                    dtype: "Int64".into(),
                    value: value.into(),
                },
            },
        );
    };
    set_parameter(&mut fixture.session, "15");
    let table = InputName::new("lookup").unwrap();
    let value = InputName::new("minimum").unwrap();
    for (name, kind) in [(&table, InputKind::Table), (&value, InputKind::Value)] {
        edit(
            &mut fixture.session,
            Edit::AddInput {
                node: fixture.changed.clone(),
                name: name.clone(),
                kind,
            },
        );
    }
    let connect_table = |session: &mut Session, source: &NodeId| {
        edit(
            session,
            Edit::Connect {
                node: fixture.changed.clone(),
                slot: Slot::Input(table.clone()),
                from: Reference::Table {
                    node: source.clone(),
                },
            },
        );
    };
    connect_table(&mut fixture.session, &first);
    edit(
        &mut fixture.session,
        Edit::Connect {
            node: fixture.changed.clone(),
            slot: Slot::Input(value),
            from: Reference::Parameter {
                node: parameters.clone(),
                name: parameter.clone(),
            },
        },
    );
    set_steps(
        &mut fixture.session,
        &fixture.changed,
        r#"{"version":1,"steps":[
      {"id":"join","call":{"entry":"LazyFrame.join","arguments":{
        "other":{"table":"lookup"},"how":{"choice":"left"},"maintain_order":{"choice":"left"},
        "left_on":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["amount"]}}},"methods":[]}}]},
        "right_on":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["amount"]}}},"methods":[]}}]}
      }}},
      {"id":"filter","call":{"entry":"LazyFrame.filter","arguments":{
        "predicates":{"list":[{"expression":{
          "root":{"entry":"polars.col","arguments":{"name":{"columns":["cost"]}}},
          "methods":[{"entry":"Expr.ge","arguments":{"other":{"expression":{"root":{"input":"minimum"},"methods":[]}}}}]
        }}]}
      }}}
    ]}"#,
    );
    let before = fixture.session.document(&fixture.changed).unwrap().1;
    let check_rows = |session: &Session, expected: &[&[&str]]| {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let (workings, mut stage) = session
            .work_out_cached(EngineContext::new(&engine, &request), &fixture.cache)
            .unwrap();
        assert!(stage.revalidate_files());
        fixture.cache.publish(&mut stage, &engine);
        let worked = workings.node(&fixture.changed).unwrap();
        assert!(worked.problems.is_empty(), "{:?}", worked.problems);
        let frame = worked.report.as_ref().unwrap().output().unwrap();
        let rows = engine
            .working_rows(&request, &frame, 10, &|| false)
            .unwrap()
            .unwrap();
        let preview = engine.render_preview(&request, &rows).unwrap();
        let actual: Vec<Vec<&str>> = preview
            .rows()
            .iter()
            .map(|row| row.iter().map(|value| value.as_deref().unwrap()).collect())
            .collect();
        assert_eq!(actual, expected);
        engine.take_observations()
    };
    let cold = check_rows(&fixture.session, &[&["22", "20"]]);
    assert_eq!(scans(&cold).len(), 4);
    assert_eq!(plans(&cold), [0, 0]);
    assert!(check_rows(&fixture.session, &[&["22", "20"]]).is_empty());

    connect_table(&mut fixture.session, &second);
    let retargeted = check_rows(&fixture.session, &[&["11", "80"], &["22", "200"]]);
    assert!(scans(&retargeted).is_empty());
    assert_eq!(plans(&retargeted), [0]);

    set_parameter(&mut fixture.session, "90");
    let changed = check_rows(&fixture.session, &[&["22", "200"]]);
    assert!(scans(&changed).is_empty());
    assert_eq!(plans(&changed), [0]);
    assert_eq!(
        fixture.session.document(&fixture.changed).unwrap().1,
        before
    );
}

#[test]
fn a_query_that_starts_empty_reuses_its_work_until_its_start_changes() {
    let engine = TestEngine::new();
    let cache = WorkedCache::default();
    let mut session = Session::new(1);
    let add_transform = |session: &mut Session, follows: Option<NodeId>| {
        edit(
            session,
            Edit::Add {
                id: NodeId::mint(),
                kind: Kind::Transform,
                follows,
                name: None,
            },
        )
        .unwrap()
    };
    let made = add_transform(&mut session, None);
    set_steps(
        &mut session,
        &made,
        r#"{"version":1,"start":{"empty":{}},"steps":[{"id":"rows","call":{
          "entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{
            "root":{"entry":"polars.lit","arguments":{"value":{"integer":1}}},"methods":[]
          }}]}}
        }}]}"#,
    );
    let after = add_transform(&mut session, Some(made.clone()));
    let walk = |session: &Session| {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let (worked, mut stage) = session
            .work_out_cached(EngineContext::new(&engine, &request), &cache)
            .unwrap();
        assert!(stage.revalidate_files());
        cache.publish(&mut stage, &engine);
        worked
    };
    let start_columns = |workings: &dageist::Workings| {
        let bindings = workings.node(&made).unwrap().bindings.as_ref().unwrap();
        assert_eq!(bindings.table_name, None);
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        engine.columns(&request, &bindings.table).unwrap()
    };
    let set_start = |session: &mut Session, start: Start| {
        let revision = session.document(&made).unwrap().1;
        session
            .edit_document(&made, revision, |document| {
                Ok::<_, std::convert::Infallible>(document.with_start(start).expect("a start"))
            })
            .unwrap()
            .unwrap();
    };

    let first = walk(&session);
    assert_eq!(plans(&engine.take_observations()), [0, 0]);
    assert_eq!(start_columns(&first), []);

    let again = walk(&session);
    assert_eq!(engine.take_observations(), [], "both transforms are reused");
    assert_eq!(
        start_columns(&again),
        [],
        "with the empty table they start from"
    );
    assert_eq!(
        again.node(&after).unwrap().columns,
        first.node(&after).unwrap().columns
    );

    set_start(&mut session, Start::ConnectedTable);
    let connected = walk(&session);
    for node in [&made, &after] {
        assert!(connected.node(node).unwrap().columns.is_none());
    }

    set_start(&mut session, Start::Empty);
    let back = walk(&session);
    assert_eq!(
        engine.take_observations(),
        [],
        "the first content still hits"
    );
    assert_eq!(start_columns(&back), []);
}

#[test]
fn a_query_that_starts_from_a_reader_reuses_its_work_until_its_file_or_its_path_changes() {
    let engine = TestEngine::new();
    let cache = WorkedCache::default();
    let scratch = Scratch::new();
    let file = |name: &str| scratch.directory.join(name);
    let corpus = |name: &str| super::corpus(name);
    fs::copy(corpus("orders.parquet"), file("data.parquet")).unwrap();
    fs::copy(corpus("orders.parquet"), file("copy.parquet")).unwrap();

    let mut session = Session::new(1).in_folder(scratch.directory.clone());
    let add = |session: &mut Session, follows: Option<NodeId>| {
        edit(
            session,
            Edit::Add {
                id: NodeId::mint(),
                kind: Kind::Transform,
                follows,
                name: None,
            },
        )
        .unwrap()
    };
    let made = add(&mut session, None);
    let after = add(&mut session, Some(made.clone()));
    set_steps(&mut session, &made, &from_reader("data.parquet"));

    let walk = |session: &Session| {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let (worked, mut stage) = session
            .work_out_cached(EngineContext::new(&engine, &request), &cache)
            .unwrap();
        assert!(stage.revalidate_files());
        cache.publish(&mut stage, &engine);
        worked
            .node(&after)
            .unwrap()
            .columns
            .as_ref()
            .unwrap()
            .iter()
            .map(|column| column.name().to_owned())
            .collect::<Vec<_>>()
    };
    let read = |observed: &[Observed]| -> Vec<PathBuf> {
        observed
            .iter()
            .filter_map(|event| match event {
                Observed::Read(_, path) => Some(path.clone()),
                _ => None,
            })
            .collect()
    };
    let orders = ["order_id", "customer", "amount"];
    let customers = ["customer", "region"];

    assert_eq!(walk(&session), orders);
    assert_eq!(read(&engine.take_observations()), [file("data.parquet")]);
    assert_eq!(walk(&session), orders);
    assert_eq!(engine.take_observations(), [], "both transforms are reused");

    // Another file takes the name of the file.
    fs::copy(corpus("customers.parquet"), file("staged.parquet")).unwrap();
    fs::rename(file("staged.parquet"), file("data.parquet")).unwrap();
    assert_eq!(walk(&session), customers);
    let rebuilt = engine.take_observations();
    assert_eq!(read(&rebuilt), [file("data.parquet")]);
    assert_eq!(plans(&rebuilt), [0, 0]);

    // An argument of the reader changes, and then changes back.
    set_steps(&mut session, &made, &from_reader("copy.parquet"));
    assert_eq!(walk(&session), orders);
    assert_eq!(read(&engine.take_observations()), [file("copy.parquet")]);
    set_steps(&mut session, &made, &from_reader("data.parquet"));
    assert_eq!(walk(&session), customers);
    assert_eq!(
        engine.take_observations(),
        [],
        "the file is still the one read"
    );

    // Another argument of the reader changes the columns, and no earlier work stays.
    set_steps(
        &mut session,
        &made,
        &from_reader_with("data.parquet", r#","row_index_name":{"string":"i"}"#),
    );
    assert_eq!(walk(&session), ["i", "customer", "region"]);
    assert_eq!(read(&engine.take_observations()), [file("data.parquet")]);

    // A file that changes before the work is published is not retained.
    set_steps(&mut session, &made, &from_reader("copy.parquet"));
    fs::copy(corpus("customers.parquet"), file("staged.parquet")).unwrap();
    fs::rename(file("staged.parquet"), file("copy.parquet")).unwrap();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (_, mut stage) = session
        .work_out_cached(EngineContext::new(&engine, &request), &cache)
        .unwrap();
    fs::copy(corpus("orders.parquet"), file("staged.parquet")).unwrap();
    fs::rename(file("staged.parquet"), file("copy.parquet")).unwrap();
    assert!(!stage.revalidate_files());
    cache.publish(&mut stage, &engine);
    engine.take_observations();
    assert_eq!(walk(&session), orders);
    assert_eq!(read(&engine.take_observations()), [file("copy.parquet")]);
}

#[test]
fn a_query_that_starts_from_a_csv_reader_reuses_its_work_until_its_file_changes() {
    let engine = TestEngine::new();
    let cache = WorkedCache::default();
    let scratch = Scratch::new();
    let file = |name: &str| scratch.directory.join(name);
    fs::copy(super::corpus("orders.csv"), file("data.csv")).unwrap();

    let mut session = Session::new(1).in_folder(scratch.directory.clone());
    let made = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: None,
            name: None,
        },
    )
    .unwrap();
    set_steps(
        &mut session,
        &made,
        r#"{"version":1,"start":{"reader":{"id":"scan_csv","call":{
          "entry":"polars.scan_csv","arguments":{"source":{"path":"data.csv"}}}}},
          "steps":[{"id":"head","call":{"entry":"LazyFrame.head","arguments":{}}}]}"#,
    );
    let walk = |session: &Session| {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let (worked, mut stage) = session
            .work_out_cached(EngineContext::new(&engine, &request), &cache)
            .unwrap();
        assert!(stage.revalidate_files());
        cache.publish(&mut stage, &engine);
        worked
            .node(&made)
            .unwrap()
            .columns
            .as_ref()
            .unwrap()
            .iter()
            .map(|column| column.name().to_owned())
            .collect::<Vec<_>>()
    };
    let read = |observed: &[Observed]| -> Vec<PathBuf> {
        observed
            .iter()
            .filter_map(|event| match event {
                Observed::Read(_, path) => Some(path.clone()),
                _ => None,
            })
            .collect()
    };
    let orders = ["order_id", "customer", "amount"];

    assert_eq!(walk(&session), orders);
    assert_eq!(read(&engine.take_observations()), [file("data.csv")]);
    assert_eq!(walk(&session), orders);
    assert_eq!(engine.take_observations(), [], "the transform is reused");

    // Another file takes the name of the file.
    fs::copy(super::corpus("customers.csv"), file("staged.csv")).unwrap();
    fs::rename(file("staged.csv"), file("data.csv")).unwrap();
    assert_eq!(walk(&session), ["customer", "region"]);
    assert_eq!(read(&engine.take_observations()), [file("data.csv")]);
}

/// A query that starts from a reader of `path` and takes its first rows.
fn from_reader(path: &str) -> String {
    from_reader_with(path, "")
}

/// [`from_reader`], whose reader is given `arguments` beside its source, each written with a comma
/// before it.
fn from_reader_with(path: &str, arguments: &str) -> String {
    format!(
        r#"{{"version":1,"start":{{"reader":{{"id":"scan_parquet","call":{{
          "entry":"polars.scan_parquet","arguments":{{"source":{{"path":"{path}"}}{arguments}}}}}}}}},
          "steps":[{{"id":"head","call":{{"entry":"LazyFrame.head","arguments":{{}}}}}}]}}"#
    )
}

#[test]
fn a_transient_directory_exchange_cannot_publish_the_columns_of_a_substituted_file_of_a_reader() {
    let scratch = Scratch::new();
    let exchange = DirectoryExchange::parquet(&scratch);
    let path = exchange.source.to_str().expect("a UTF-8 path").to_owned();
    let mut session = Session::new(1);
    let transform = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            name: None,
            kind: Kind::Transform,
            follows: None,
        },
    )
    .unwrap();
    set_steps(&mut session, &transform, &from_reader(&path));
    let cache = WorkedCache::default();
    let engine = TestEngine::new();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::<dyn dageist_engine_contract::GraphEngine>::new(&engine, &request);
    let columns = |worked: &dageist::Workings| -> Vec<String> {
        let worked = worked.node(&transform).unwrap();
        assert!(worked.problems.is_empty(), "{:?}", worked.problems);
        worked
            .columns
            .as_ref()
            .unwrap()
            .iter()
            .map(|column| column.name().to_owned())
            .collect()
    };
    let orders = ["order_id", "customer", "amount"];

    *engine.exchange.lock().unwrap() = Some((ReadBoundary::ReadFile, exchange));
    let (worked, mut stage) = session.work_out_cached(context, &cache).unwrap();
    assert!(
        engine
            .take_observations()
            .contains(&Observed::DirectoryExchange(vec![
                "customer".into(),
                "region".into()
            ])),
        "the read saw the substituted directory"
    );
    assert_eq!(columns(&worked), orders);
    assert!(stage.revalidate_files());
    cache.publish(&mut stage, &engine);

    let (next, mut next_stage) = session.work_out_cached(context, &cache).unwrap();
    assert_eq!(columns(&next), orders);
    assert!(next_stage.revalidate_files());
    cache.publish(&mut next_stage, &engine);
    engine.take_observations();
    let (warm, _) = session.work_out_cached(context, &cache).unwrap();
    assert_eq!(columns(&warm), orders);
    assert!(engine.take_observations().is_empty());
}
