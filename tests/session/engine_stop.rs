//! Working the graph out meets an engine that ended: the walk is made again once, whichever way
//! the graph is worked out, and any other failure, or a second end, is reported as it came.

use dageist_engine_contract::{
    DocumentRuns, FrameCaching, FrameColumns, FrameRows, FrameScans, FrameSchemas, InputReads,
    Previews, SampleTables, StoredTables,
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dageist::{Session, WorkedCache, Workings};
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Block, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    EngineContext, EngineError, FileFormat, Frame as EngineFrame, InputDescription, InputError,
    Inputs, OperationResult, ParquetTable, PolarsPanic, Preview, SampleSpec, Scalar, Schema,
    StaleHandle, StepId, Table, TableMetadata, TableRef,
};
use dageist_graph::NodeId;
use std::io;

use super::{InProcessEngine, RequestContext, WorkingRows, engine, source};

/// An engine that answers as the native one does, except that its first scans fail as told.
struct Interrupted {
    failures: Mutex<VecDeque<EngineError>>,
    scans: Mutex<usize>,
    /// The deadline each scan was asked under.
    deadlines: Mutex<Vec<Instant>>,
    /// What happens as the first failure is given, as a caller cancelling would.
    on_failure: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Interrupted {
    fn failing(failures: impl IntoIterator<Item = EngineError>) -> Self {
        Self {
            failures: Mutex::new(failures.into_iter().collect()),
            scans: Mutex::new(0),
            deadlines: Mutex::new(Vec::new()),
            on_failure: Mutex::new(None),
        }
    }

    fn scans(&self) -> usize {
        *self.scans.lock().unwrap()
    }

    fn deadlines(&self) -> Vec<Instant> {
        self.deadlines.lock().unwrap().clone()
    }

    fn native(&self) -> &InProcessEngine {
        engine()
    }
}

macro_rules! delegate {
    ($(fn $name:ident($($argument:ident: $kind:ty),*) -> $result:ty;)*) => {
        $(fn $name(&self, $($argument: $kind),*) -> $result {
            self.native().$name($($argument),*)
        })*
    };
}

impl FrameCaching for Interrupted {}

impl FrameScans for Interrupted {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<EngineFrame> {
        *self.scans.lock().unwrap() += 1;
        self.deadlines.lock().unwrap().push(request.deadline());
        if let Some(failure) = self.failures.lock().unwrap().pop_front() {
            if let Some(hook) = self.on_failure.lock().unwrap().take() {
                hook();
            }
            return Err(QueryError::Engine(failure));
        }
        self.native().scan(request, path, format)
    }
}

impl FrameSchemas for Interrupted {
    delegate! {
        fn schema(request: &RequestContext, frame: &EngineFrame) -> OperationResult<Schema>;
    }
}

impl FrameColumns for Interrupted {
    delegate! {
        fn columns(request: &RequestContext, frame: &EngineFrame) -> OperationResult<Vec<ColumnDescription>>;
    }
}

impl FrameRows for Interrupted {
    delegate! {
        fn working_rows(request: &RequestContext, frame: &EngineFrame, rows: usize, stop: &dyn Fn() -> bool)
            -> OperationResult<Option<WorkingRows>>;
    }
}

impl DocumentRuns for Interrupted {
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        self.native()
            .execute_document(request, inputs, mode, steps, gate)
    }
}

impl Previews for Interrupted {
    delegate! {
        fn render_preview(request: &RequestContext, rows: &WorkingRows) -> OperationResult<Preview>;
    }
}

impl InputReads for Interrupted {
    delegate! {
        fn read_column(request: &RequestContext, frame: &EngineFrame, column: &str)
            -> Result<ConnectedColumn, QueryError<InputError>>;
        fn read_parameter(request: &RequestContext, dtype: &str, text: &str) -> Result<Scalar, QueryError<InputError>>;
        fn describe_inputs(request: &RequestContext, inputs: &Inputs) -> Result<Vec<InputDescription>, QueryError<InputError>>;
    }
}

impl SampleTables for Interrupted {
    delegate! {
        fn generate_sample(request: &RequestContext, directory: &Path, spec: SampleSpec)
            -> OperationResult<Vec<PathBuf>>;
        fn load_keys(request: &RequestContext, directory: &Path, key_column: &str, keys: u32) -> OperationResult<Table>;
    }
}

impl StoredTables for Interrupted {
    delegate! {
        fn open_parquet(request: &RequestContext, directory: &Path) -> OperationResult<ParquetTable>;
        fn table_metadata(request: &RequestContext, table: TableRef<'_>) -> OperationResult<TableMetadata>;
        fn block(request: &RequestContext, table: TableRef<'_>, offset: usize, length: usize, columns: &[String])
            -> OperationResult<Block>;
    }
}

fn stopped() -> EngineError {
    EngineError::stopped("engine subprocess", io::Error::other("worker closed"))
}

fn out_of_memory() -> EngineError {
    EngineError::out_of_memory(
        "engine subprocess",
        io::Error::other("worker ran out of memory and ended"),
    )
}

fn panicked() -> EngineError {
    EngineError::panicked(PolarsPanic::new(
        "cannot get ref Float64 from Boolean",
        Some("vendor/polars/crates/polars-core/src/series/mod.rs:10:5"),
    ))
}

fn stale() -> EngineError {
    EngineError::stale_handle("engine handle", StaleHandle::Frame)
}

fn one_source() -> (Session, NodeId) {
    let mut session = Session::new(1);
    let orders = source(&mut session, "Orders", "orders.csv");
    (session, orders)
}

fn orders_columns(workings: &Workings, orders: &NodeId) -> Vec<String> {
    workings
        .node(orders)
        .and_then(|worked| worked.columns.as_ref())
        .expect("the source gives its columns")
        .iter()
        .map(|column| column.name().to_owned())
        .collect()
}

const ORDERS: [&str; 3] = ["order_id", "customer", "amount"];

/// The ways of working the graph out as a whole, each of which gives its workings.
type Way = fn(&Session, &Interrupted, &NodeId, &RequestContext) -> Result<Workings, EngineError>;

/// The request every way is given: one deadline for the whole of it.
fn within_a_minute() -> RequestContext {
    RequestContext::within(Duration::from_secs(60))
}

const WAYS: [(&str, Way); 5] = [
    ("work_out_with", |session, engine, _, request| {
        session.work_out_with(EngineContext::new(engine, request))
    }),
    ("work_out_until", |session, engine, _, request| {
        session
            .work_out_until(EngineContext::new(engine, request), &|| false)
            .map(|workings| workings.unwrap())
    }),
    (
        "work_out_targets_until",
        |session, engine, orders, request| {
            session
                .work_out_targets_until(
                    EngineContext::new(engine, request),
                    std::slice::from_ref(orders),
                    &|| false,
                )
                .map(|workings| workings.unwrap())
        },
    ),
    ("work_out_cached", |session, engine, _, request| {
        session
            .work_out_cached(EngineContext::new(engine, request), &WorkedCache::default())
            .map(|(workings, _)| workings)
    }),
    (
        "work_out_targets_cached_until",
        |session, engine, orders, request| {
            session
                .work_out_targets_cached_until(
                    EngineContext::new(engine, request),
                    std::slice::from_ref(orders),
                    &|| false,
                    &WorkedCache::default(),
                )
                .map(|worked| worked.unwrap().0)
        },
    ),
];

#[test]
fn every_way_of_working_the_graph_out_is_made_again_once_after_the_engine_ended() {
    for (name, way) in WAYS {
        for ending in [stopped as fn() -> EngineError, stale] {
            let (session, orders) = one_source();
            let interrupted = Interrupted::failing([ending()]);
            let workings = way(&session, &interrupted, &orders, &within_a_minute())
                .unwrap_or_else(|error| panic!("{name} is made again: {error}"));
            assert_eq!(orders_columns(&workings, &orders), ORDERS, "{name}");
            assert_eq!(interrupted.scans(), 2, "{name} scans once for each walk");
        }
    }
}

#[test]
fn every_engine_call_of_a_work_out_has_the_callers_deadline_which_the_second_walk_does_not_renew() {
    for (name, way) in WAYS {
        let (session, orders) = one_source();
        let interrupted = Interrupted::failing([stopped()]);
        let request = within_a_minute();
        way(&session, &interrupted, &orders, &request)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(
            interrupted.deadlines(),
            [request.deadline(); 2],
            "{name} asks the engine once for each walk, under the deadline it was given"
        );
    }
}

#[test]
fn a_deadline_that_passes_as_the_engine_ends_stops_the_second_walk() {
    for (name, way) in WAYS {
        let (session, orders) = one_source();
        let interrupted = Interrupted::failing([stopped()]);
        let request = RequestContext::within(Duration::from_millis(100));
        let deadline = request.deadline();
        // The engine ends only after the deadline has passed, which is the behavior under test,
        // so the wait is for exactly that time.
        *interrupted.on_failure.lock().unwrap() = Some(Box::new(move || {
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            std::thread::sleep(Duration::from_millis(10));
        }));
        let error = way(&session, &interrupted, &orders, &request).expect_err(name);
        assert!(error.is_deadline_exceeded(), "{name}: {error}");
        assert_eq!(interrupted.scans(), 1, "{name} is not walked again");
    }
}

#[test]
fn a_second_end_of_the_engine_is_reported_as_the_stop_it_is() {
    for (name, way) in WAYS {
        let (session, orders) = one_source();
        let interrupted = Interrupted::failing([stopped(), stopped(), stopped()]);
        let error = way(&session, &interrupted, &orders, &within_a_minute()).expect_err(name);
        assert!(error.is_stopped(), "{name}: {error}");
        assert_eq!(interrupted.scans(), 2, "{name} is made again once, no more");
    }
}

#[test]
fn an_engine_that_ran_out_of_memory_is_not_asked_again_by_any_way_of_working_the_graph_out() {
    for (name, way) in WAYS {
        let (session, orders) = one_source();
        // The scan after the first would be answered: only a walk made again would reach it.
        let interrupted = Interrupted::failing([out_of_memory()]);
        let error = way(&session, &interrupted, &orders, &within_a_minute()).expect_err(&format!(
            "{name} is not made again after the engine ran out of memory"
        ));
        assert!(
            error.is_out_of_memory() && error.is_stopped(),
            "{name}: {error}"
        );
        assert_eq!(interrupted.scans(), 1, "{name} asks the engine once");
    }
}

#[test]
fn a_step_that_panicked_polars_is_not_asked_again_by_any_way_of_working_the_graph_out() {
    for (name, way) in WAYS {
        let (session, orders) = one_source();
        // The scan after the first would be answered: only a walk made again would reach it.
        let interrupted = Interrupted::failing([panicked()]);
        let error = way(&session, &interrupted, &orders, &within_a_minute())
            .expect_err(&format!("{name} is not made again after Polars panicked"));
        assert!(error.is_panicked(), "{name}: {error}");
        assert_eq!(interrupted.scans(), 1, "{name} asks the engine once");
    }
}

#[test]
fn a_failure_that_is_not_the_end_of_the_engine_is_not_made_again() {
    let failures: [fn() -> EngineError; 4] = [
        || EngineError::backend(io::Error::other("a backend failure")),
        || EngineError::request("engine handle", "no such column"),
        || EngineError::unavailable("engine subprocess", io::Error::other("incompatible")),
        || EngineError::deadline_exceeded("engine request"),
    ];
    for (name, way) in WAYS {
        for failure in failures {
            let (session, orders) = one_source();
            let interrupted = Interrupted::failing([failure()]);
            let error = way(&session, &interrupted, &orders, &within_a_minute()).expect_err(name);
            assert!(!error.is_engine_ended(), "{name}: {error}");
            assert_eq!(interrupted.scans(), 1, "{name}: {error}");
        }
    }
}

#[test]
fn a_request_cancelled_as_the_engine_ended_is_not_walked_again() {
    let (session, _) = one_source();
    let request = Arc::new(RequestContext::within(std::time::Duration::from_secs(60)));
    let interrupted = Interrupted::failing([stopped()]);
    let cancelling = Arc::clone(&request);
    *interrupted.on_failure.lock().unwrap() = Some(Box::new(move || cancelling.cancel()));
    let error = session
        .work_out_with(EngineContext::new(&interrupted, &request))
        .expect_err("a cancelled request fails");
    assert!(error.is_cancelled(), "{error}");
    assert_eq!(interrupted.scans(), 1);
}
