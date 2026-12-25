use std::path::Path;
use std::sync::Arc;

use dageist_engine_client::WorkerFailure;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Call, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    DocumentRuns, EngineContext, EngineError, FileFormat, Frame, FrameCaching, FrameColumns,
    FrameRows, FrameScans, GraphEngine, InputDescription, InputError, InputReads, Inputs,
    OperationResult, Preview, Previews, RequestContext, Scalar, StepId, WorkingRows,
};
use serde_json::Value;

use super::{Fixture, one_step};
use crate::node::bindings_of;

/// An engine that ends a document run as it is told to, and answers only what working a graph
/// out asks of one.
enum CountedFailure {
    WorkerExited,
    PolarsRejected,
}

macro_rules! unexpected_operations {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ty;)*) => {$(
        fn $name(&self, $($arg: $ty),*) -> $out {
            panic!("unexpected counted fixture operation: {}", stringify!($name))
        }
    )*};
}

impl FrameCaching for CountedFailure {}

impl FrameScans for CountedFailure {
    unexpected_operations! {
        scan(_cx: &RequestContext, _path: &Path, _format: FileFormat) -> OperationResult<Frame>;
        read_file(_cx: &RequestContext, _reader: &Call, _file: &Path) -> OperationResult<Frame>;
        empty_frame(_cx: &RequestContext) -> OperationResult<Frame>;
    }
}

impl FrameColumns for CountedFailure {
    unexpected_operations! {
        columns(_cx: &RequestContext, _frame: &Frame) -> OperationResult<Vec<ColumnDescription>>;
    }
}

impl FrameRows for CountedFailure {
    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        crate::test_support::fixture_engine().working_rows(request, frame, rows, stop)
    }
}

impl DocumentRuns for CountedFailure {
    fn execute_document<'doc>(
        &self,
        _request: &RequestContext,
        _inputs: &Inputs,
        mode: DocumentMode<'_>,
        _steps: &[StepId],
        _gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        assert!(matches!(mode, DocumentMode::Counted(_)));
        Err(match self {
            Self::WorkerExited => QueryError::Engine(EngineError::stopped(
                "engine subprocess",
                Arc::new(WorkerFailure::Exited {
                    status: None,
                    stderr: Vec::new(),
                }),
            )),
            Self::PolarsRejected => {
                QueryError::Rejected(EngineError::request("", "a native document failure"))
            }
        })
    }
}

impl Previews for CountedFailure {
    unexpected_operations! {
        render_preview(_cx: &RequestContext, _rows: &WorkingRows) -> OperationResult<Preview>;
    }
}

impl InputReads for CountedFailure {
    unexpected_operations! {
        read_column(_cx: &RequestContext, _frame: &Frame, _name: &str) -> Result<ConnectedColumn, QueryError<InputError>>;
        parse_parameter(_cx: &RequestContext, _dtype: &str, _text: &str) -> Result<Scalar, QueryError<InputError>>;
        describe_inputs(_cx: &RequestContext, _inputs: &Inputs) -> Result<Vec<InputDescription>, QueryError<InputError>>;
    }
}

fn report_errors(failure: &CountedFailure) -> [Value; 2] {
    let fixture = Fixture::new();
    let seed = fixture.seed();
    let snapshot = fixture.workspace.snapshot();
    let bindings = bindings_of(&snapshot, &fixture.target, fixture.workspace.engine())
        .expect("the working input is bound");
    let document = one_step("LazyFrame.reverse");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::<dyn GraphEngine>::new(failure, &request);

    let cold = crate::node::run_view(&document, &bindings, context).expect_err("cold report");
    let warm = seed
        .input()
        .run(&document, &bindings.inputs, context)
        .expect_err("prepared report");
    [cold, warm.into()].map(|error| serde_json::to_value(error).unwrap())
}

#[test]
fn worker_exit_keeps_its_kind_for_cold_and_prepared_reports() {
    let errors = report_errors(&CountedFailure::WorkerExited);
    let messages = errors.each_ref().map(|error| error["message"].as_str());
    assert_eq!(
        messages,
        [Some("step document failed: engine subprocess: worker closed its output"); 2],
    );
    let kinds = errors.each_ref().map(|error| error["kind"].as_str());
    assert_eq!(kinds, [Some("engineStopped"); 2]);
}

#[test]
fn polars_rejection_keeps_its_kind_for_cold_and_prepared_reports() {
    let errors = report_errors(&CountedFailure::PolarsRejected);
    let messages = errors.each_ref().map(|error| error["message"].as_str());
    assert_eq!(
        messages,
        [Some("step document failed: a native document failure"); 2]
    );
    let kinds = errors.each_ref().map(|error| error["kind"].as_str());
    assert_eq!(kinds, [Some("failed"); 2]);
}
