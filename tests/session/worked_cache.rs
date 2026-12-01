//! Graph results are reused across exact snapshots, only while their inputs and engine match.

use std::fs::{self, FileTimes};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use dageist_editor::document::Outcome;
use dageist_engine_contract::polars::{
    DateReadError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, MomentDtype,
    PatternError, QueryError, QuestionContext, RangeCount, RangeError, RangeRequest,
};
use dageist_engine_contract::{
    Block, ColumnDescription, ConnectedColumn, DocumentDtype, DocumentExecution, DocumentGate,
    DocumentMode, Dtype, EngineContext, EngineError, FileFormat, Frame as EngineFrame,
    InputDescription, InputError, Inputs, LiteralValue, OperationResult, ParquetTable, Preview,
    SampleSpec, Scalar, Schema, StepDecision, StepId, Table, TableMetadata, TableRef, WalkTurn,
};

use super::{Edit, Engine, File, Format, InProcessEngine, Kind, NodeId, RequestContext, Session};
use super::{WorkingRows, edit, set_steps};

#[derive(Debug, PartialEq, Eq)]
enum Observed {
    Scan(usize, PathBuf),
    Plan(usize),
    Literal(usize, LiteralValue),
}

struct TestEngine {
    backends: [InProcessEngine; 2],
    generation: AtomicUsize,
    observed: Mutex<Vec<Observed>>,
}

impl TestEngine {
    fn new() -> Self {
        Self {
            backends: [InProcessEngine::new(), InProcessEngine::new()],
            generation: AtomicUsize::new(0),
            observed: Mutex::default(),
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
}

macro_rules! delegate {
    ($(fn $name:ident($($argument:ident: $kind:ty),*) -> $result:ty;)*) => {
        $(fn $name(&self, $($argument: $kind),*) -> $result {
            self.native().$name($($argument),*)
        })*
    };
}

impl LocalPolarsQuestions for TestEngine {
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
        fn typed_literal(request: &RequestContext, value: &LiteralValue, dtype: &DocumentDtype)
            -> Result<Scalar, QueryError<LiteralError>>;
        fn read_date(request: &RequestContext, text: &str) -> Result<String, QueryError<DateReadError>>;
        fn check_pattern(request: &RequestContext, text: &str) -> Result<(), QueryError<PatternError>>;
        fn pattern_groups(request: &RequestContext, text: &str) -> Result<Vec<String>, QueryError<PatternError>>;
        fn check_duration(request: &RequestContext, text: &str, using: DurationUse, on: &MomentDtype)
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

impl Engine for TestEngine {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<EngineFrame> {
        let generation = self.generation();
        let frame = self.backends[generation].scan(request, path, format)?;
        self.observe(Observed::Scan(generation, path.to_owned()));
        Ok(frame)
    }

    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        let generation = self.generation();
        if matches!(&mode, DocumentMode::Plan { .. }) {
            self.observe(Observed::Plan(generation));
        }
        self.backends[generation].execute_document(
            request,
            inputs,
            mode,
            steps,
            &mut CountQuestions { engine: self, gate },
        )
    }

    delegate! {
        fn schema(request: &RequestContext, frame: &EngineFrame) -> OperationResult<Schema>;
        fn columns(request: &RequestContext, frame: &EngineFrame) -> OperationResult<Vec<ColumnDescription>>;
        fn working_rows(request: &RequestContext, frame: &EngineFrame, rows: usize, stop: &dyn Fn() -> bool)
            -> OperationResult<Option<WorkingRows>>;
        fn render_preview(request: &RequestContext, rows: &WorkingRows) -> OperationResult<Preview>;
        fn read_column(request: &RequestContext, frame: &EngineFrame, column: &str)
            -> Result<ConnectedColumn, QueryError<InputError>>;
        fn read_parameter(request: &RequestContext, dtype: &str, text: &str) -> Result<Scalar, QueryError<InputError>>;
        fn describe_inputs(request: &RequestContext, inputs: &Inputs) -> Result<Vec<InputDescription>, QueryError<InputError>>;
        fn generate_sample(request: &RequestContext, directory: &Path, spec: SampleSpec)
            -> OperationResult<Vec<PathBuf>>;
        fn load_keys(request: &RequestContext, directory: &Path, key_column: &str, keys: u32) -> OperationResult<Table>;
        fn open_parquet(request: &RequestContext, directory: &Path) -> OperationResult<ParquetTable>;
        fn table_metadata(request: &RequestContext, table: TableRef<'_>) -> OperationResult<TableMetadata>;
        fn block(request: &RequestContext, table: TableRef<'_>, offset: usize, length: usize, columns: &[String])
            -> OperationResult<Block>;
    }
}

struct Fixture {
    directory: Scratch,
    session: Session,
    changed: NodeId,
    unrelated: NodeId,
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
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.file(name)
    }

    fn replace_source(&self) {
        use std::os::unix::fs::MetadataExt;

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
        assert_ne!(before.ino(), after.ino());
    }

    fn result(&self, engine: &TestEngine, expected: &[&str]) -> EngineFrame {
        let snapshot = self.session.clone();
        let request = RequestContext::local();
        let worked = snapshot
            .work_out_with(EngineContext::new(engine, &request))
            .unwrap();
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

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let directory = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("dageist-worked-{}", NodeId::mint()));
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}.csv"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn add_filter(session: &mut Session, path: &Path) -> NodeId {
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
    let document = r#"{"version":1,"steps":[{"id":"floor","call":{
      "entry":"LazyFrame.filter","arguments":{"predicates":{"many":[{"expression":{
        "start":{"entry":"polars.col","arguments":{"name":{"columns":["amount"]}}},
        "then":[{"entry":"Expr.ge","arguments":{"other":{"expression":{
          "start":{"entry":"polars.lit","arguments":{"value":{"integer":FLOOR}}},"then":[]
        }}}}]
      }}]}}
    }}]}"#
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
            Observed::Plan(generation) => Some(*generation),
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
