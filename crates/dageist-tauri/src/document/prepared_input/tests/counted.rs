use std::path::{Path, PathBuf};
use std::sync::Arc;

use dageist::Bindings;
use dageist_engine_client::WorkerFailure;
use dageist_engine_contract::polars::{
    DateReadError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, MomentDtype,
    PatternError, QueryError, RangeCount, RangeError, RangeRequest,
};
use dageist_engine_contract::{
    Block, ColumnDescription, ConnectedColumn, DocumentDtype, DocumentExecution, DocumentGate,
    DocumentMode, Dtype, Engine, EngineContext, EngineError, FileFormat, Frame, InputDescription,
    InputError, Inputs, LiteralValue, OperationResult, ParquetTable, Preview, RequestContext,
    SampleSpec, Scalar, Schema, StepId, Table, TableMetadata, TableRef, WorkingRows,
};
use serde_json::Value;

use super::{Directory, PreparedInput, one_step};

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

impl LocalPolarsQuestions for CountedFailure {
    unexpected_operations! {
        literal_dtype(_cx: &RequestContext, _value: &LiteralValue) -> Result<Option<Dtype>, QueryError<LiteralError>>;
        typed_literal(_cx: &RequestContext, _value: &LiteralValue, _dtype: &DocumentDtype) -> Result<Scalar, QueryError<LiteralError>>;
        read_date(_cx: &RequestContext, _text: &str) -> Result<String, QueryError<DateReadError>>;
        check_pattern(_cx: &RequestContext, _text: &str) -> Result<(), QueryError<PatternError>>;
        pattern_groups(_cx: &RequestContext, _text: &str) -> Result<Vec<String>, QueryError<PatternError>>;
        check_duration(_cx: &RequestContext, _text: &str, _using: DurationUse, _on: &MomentDtype) -> Result<(), QueryError<DurationError>>;
        range_count(_cx: &RequestContext, _range: &RangeRequest) -> Result<RangeCount, QueryError<RangeError>>;
    }
}

impl Engine for CountedFailure {
    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        crate::test_support::fixture_engine().working_rows(request, frame, rows, stop)
    }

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
            Self::WorkerExited => QueryError::Engine(EngineError::with_backend(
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

    unexpected_operations! {
        scan(_cx: &RequestContext, _path: &Path, _format: FileFormat) -> OperationResult<Frame>;
        schema(_cx: &RequestContext, _frame: &Frame) -> OperationResult<Schema>;
        columns(_cx: &RequestContext, _frame: &Frame) -> OperationResult<Vec<ColumnDescription>>;
        render_preview(_cx: &RequestContext, _rows: &WorkingRows) -> OperationResult<Preview>;
        read_column(_cx: &RequestContext, _frame: &Frame, _name: &str) -> Result<ConnectedColumn, QueryError<InputError>>;
        read_parameter(_cx: &RequestContext, _dtype: &str, _text: &str) -> Result<Scalar, QueryError<InputError>>;
        describe_inputs(_cx: &RequestContext, _inputs: &Inputs) -> Result<Vec<InputDescription>, QueryError<InputError>>;
        generate_sample(_cx: &RequestContext, _dir: &Path, _spec: SampleSpec) -> OperationResult<Vec<PathBuf>>;
        load_keys(_cx: &RequestContext, _dir: &Path, _column: &str, _keys: u32) -> OperationResult<Table>;
        open_parquet(_cx: &RequestContext, _dir: &Path) -> OperationResult<ParquetTable>;
        table_metadata(_cx: &RequestContext, _table: TableRef<'_>) -> OperationResult<TableMetadata>;
        block(_cx: &RequestContext, _table: TableRef<'_>, _offset: usize, _length: usize, _columns: &[String]) -> OperationResult<Block>;
    }
}

fn report_errors(failure: &CountedFailure) -> [Value; 2] {
    let files = Directory::new();
    let path = files.file("source.csv", "value\n1\n2\n");
    let request = RequestContext::local();
    let fixture = crate::test_support::fixture_engine().as_ref();
    let bindings = Bindings {
        start_name: "source".to_owned(),
        start: fixture.scan(&request, &path, FileFormat::Csv).unwrap(),
        inputs: Inputs::new(),
    };
    let document = one_step("LazyFrame.reverse");
    let prepared =
        PreparedInput::load(&bindings, 2, EngineContext::new(fixture, &request)).unwrap();
    let context = EngineContext::new(failure, &request);

    let cold = crate::node::run_view(&document, &bindings, context).expect_err("cold report");
    let warm = prepared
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
        [Some("running the document: engine subprocess: worker closed its output"); 2],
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
        [Some("running the document: a native document failure"); 2]
    );
    let kinds = errors.each_ref().map(|error| error["kind"].as_str());
    assert_eq!(kinds, [Some("failed"); 2]);
}
