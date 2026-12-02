//! Neutral authored and engine-question fixtures for editor tests.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::{
    DateReadError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, MomentDtype,
    PatternError, QueryError, RangeCount, RangeError, RangeRequest,
};
use dageist_engine_contract::{
    Block, ColumnDescription, ConnectedColumn, DocumentDtype, DocumentExecution, DocumentGate,
    DocumentMode, Dtype, Engine, EngineContext, Field, FileFormat, Frame, HandleOwner,
    InputDescription, InputError, Inputs, LiteralValue, OperationResult, ParquetTable, Preview,
    SampleSpec, Scalar, Schema, StepId, Table, TableMetadata, TableRef, TimeZonePolicy,
    WorkingRows,
};

#[path = "../../../../tests/support/document_json.rs"]
mod document_json;
#[path = "../../../../tests/support/editor_questions.rs"]
mod editor_questions;

pub use document_json::*;
use editor_questions::{DurationReply, FixtureQuestions, RangeReply, TypedLiteralReply};

pub struct FixtureEngine {
    owner: HandleOwner,
    questions: FixtureQuestions,
}

impl FixtureEngine {
    fn new() -> Self {
        Self {
            owner: HandleOwner::new(),
            questions: FixtureQuestions {
                basic_literals: true,
                ..FixtureQuestions::default()
            },
        }
    }

    pub fn with_duration(reply: DurationReply) -> Self {
        let mut engine = Self::new();
        engine.questions.duration = Some(reply);
        engine
    }

    pub fn with_typed_literal(reply: TypedLiteralReply) -> Self {
        let mut engine = Self::new();
        engine.questions.typed_literal = Some(reply);
        engine
    }

    /// An engine that resolves time zones under `policy`, as the host chose it.
    pub fn with_time_zone_policy(policy: TimeZonePolicy) -> Self {
        let mut engine = Self::new();
        engine.questions.time_zone_policy = policy;
        engine
    }

    pub fn with_range(reply: RangeReply) -> Self {
        let mut engine = Self::new();
        engine.questions.range = Some(reply);
        // An interval is read as a duration whatever its words, so that the range is what is asked.
        engine.questions.duration = Some(|_, _, _| Ok(()));
        engine
    }

    pub fn context<'a>(&'a self, request: &'a RequestContext) -> EngineContext<'a> {
        EngineContext::new(self, request)
    }

    pub fn frame(&self, schema: Schema) -> Frame {
        Frame::with_payload(&self.owner, schema)
    }

    pub fn column(&self, dtype: Dtype) -> ConnectedColumn {
        ConnectedColumn::with_payload(&self.owner, (), dtype)
    }
}

pub fn fixture_engine() -> &'static FixtureEngine {
    static ENGINE: OnceLock<FixtureEngine> = OnceLock::new();
    ENGINE.get_or_init(FixtureEngine::new)
}

pub fn engine_context(request: &RequestContext) -> EngineContext<'_> {
    fixture_engine().context(request)
}

pub fn schema<const N: usize>(columns: [(&str, Dtype); N]) -> Schema {
    Schema::try_from_fields(
        columns
            .into_iter()
            .map(|(name, dtype)| Field::new(name, dtype))
            .collect(),
    )
    .expect("the schema fixture has unique field names")
}

pub fn storyboard_text() -> String {
    include_str!("../../../dageist-polars/tests/corpus/timing/steps.json").to_owned()
}

impl LocalPolarsQuestions for FixtureEngine {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        self.questions.time_zone_policy()
    }

    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        self.questions.literal_dtype(context, value)
    }

    fn typed_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        self.questions.typed_literal(context, value, dtype)
    }

    fn read_date(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<String, QueryError<DateReadError>> {
        self.questions.read_date(context, text)
    }

    fn check_pattern(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        self.questions.check_pattern(context, text)
    }

    fn pattern_groups(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        self.questions.pattern_groups(context, text)
    }

    fn check_duration(
        &self,
        context: &RequestContext,
        text: &str,
        using: DurationUse,
        on: &MomentDtype,
    ) -> Result<(), QueryError<DurationError>> {
        self.questions.check_duration(context, text, using, on)
    }

    fn range_count(
        &self,
        context: &RequestContext,
        request: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        self.questions.range_count(context, request)
    }
}

impl Engine for FixtureEngine {
    fn scan(&self, _: &RequestContext, _: &Path, _: FileFormat) -> OperationResult<Frame> {
        panic!("an editor fixture cannot scan files")
    }

    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        request.check().map_err(QueryError::Engine)?;
        Ok(frame
            .payload::<Schema>(&self.owner)
            .expect("a frame from this fixture engine")
            .clone())
    }

    fn columns(&self, _: &RequestContext, _: &Frame) -> OperationResult<Vec<ColumnDescription>> {
        panic!("an editor fixture cannot describe columns")
    }

    fn working_rows(
        &self,
        _: &RequestContext,
        _: &Frame,
        _: usize,
        _: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        panic!("an editor fixture cannot collect working rows")
    }

    fn execute_document<'doc>(
        &self,
        _: &RequestContext,
        _: &Inputs,
        _: DocumentMode<'_>,
        _: &[StepId],
        _: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        panic!("an editor fixture cannot execute a document")
    }

    fn render_preview(&self, _: &RequestContext, _: &WorkingRows) -> OperationResult<Preview> {
        panic!("an editor fixture cannot render a preview")
    }

    fn read_column(
        &self,
        _: &RequestContext,
        _: &Frame,
        _: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        panic!("an editor fixture cannot read a column")
    }

    fn read_parameter(
        &self,
        _: &RequestContext,
        _: &str,
        _: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        panic!("an editor fixture cannot read a parameter value")
    }

    fn describe_inputs(
        &self,
        _: &RequestContext,
        _: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        panic!("an editor fixture cannot describe input values")
    }

    fn generate_sample(
        &self,
        _: &RequestContext,
        _: &Path,
        _: SampleSpec,
    ) -> OperationResult<Vec<PathBuf>> {
        panic!("an editor fixture cannot generate a sample table")
    }

    fn load_keys(&self, _: &RequestContext, _: &Path, _: &str, _: u32) -> OperationResult<Table> {
        panic!("an editor fixture cannot load keys")
    }

    fn open_parquet(&self, _: &RequestContext, _: &Path) -> OperationResult<ParquetTable> {
        panic!("an editor fixture cannot open Parquet")
    }

    fn table_metadata(
        &self,
        _: &RequestContext,
        _: TableRef<'_>,
    ) -> OperationResult<TableMetadata> {
        panic!("an editor fixture cannot describe a table")
    }

    fn block(
        &self,
        _: &RequestContext,
        _: TableRef<'_>,
        _: usize,
        _: usize,
        _: &[String],
    ) -> OperationResult<Block> {
        panic!("an editor fixture cannot read a block")
    }
}
