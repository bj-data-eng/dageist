//! The Polars implementation of the engine's frame, table and document operations.

use std::path::{Path, PathBuf};

use dageist_catalog::allowed::describe_columns;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Block, Call, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    DocumentRuns, EngineError, FileFormat, Frame, FrameCache, FrameCacheGeneration, FrameCaching,
    FrameColumns, FrameRows, FrameScans, FrameSchemas, HandleError, InputDescription, InputError,
    InputReads, Inputs, OperationResult, ParkedFrame, ParquetTable, Preview, Previews,
    RequestContext, SampleSpec, SampleTables, Scalar, Schema, StepId, StoredTables, Table,
    TableMetadata, TableRef, WorkingRows,
};
use polars::prelude::{DataFrame, LazyFrame};

use crate::execution::execute_native;
use crate::frame;
use crate::inputs;
use crate::questions::InProcessEngine;
use crate::sample::generate_documents_for_request;
use crate::stored::ParquetTable as Stored;
use crate::table::Table as WorkingWindow;

/// The plan of a frame whose rows are those of a reader's one opened file: the frame of the
/// reader, or the output of a document with no steps on such a frame. Polars knows no name for an
/// opened file, so an error of its rows names the file.
struct ReaderPlan {
    plan: LazyFrame,
    file: PathBuf,
}

impl InProcessEngine {
    /// The frame of `plan`, the scan of a reader of the file at `file`.
    fn frame_of_a_reader(&self, plan: LazyFrame, file: &Path) -> Frame {
        Frame::with_payload(
            self.handle_owner(),
            ReaderPlan {
                plan,
                file: file.to_owned(),
            },
        )
    }

    /// The frame of `plan`, the output of a document with no steps on `source`. Its rows are
    /// those of `source`, so it keeps the file that `source` reads.
    pub(crate) fn frame_of_no_steps(&self, plan: LazyFrame, source: &Frame) -> Frame {
        match self.file_of(source) {
            Some(file) => self.frame_of_a_reader(plan, file),
            None => self.frame_from_lazy(plan),
        }
    }

    /// The file of the reader whose rows `frame` gives, where it gives the rows of one.
    fn file_of<'a>(&self, frame: &'a Frame) -> Option<&'a Path> {
        let read = frame.payload::<ReaderPlan>(self.handle_owner()).ok()?;
        Some(&read.file)
    }

    test_util_pub! {
        /// Issues a frame for an existing Polars plan, for native fixtures and adapter use.
        #[must_use]
        fn frame_from_lazy(&self, frame: LazyFrame) -> Frame {
            Frame::with_payload(self.handle_owner(), frame)
        }
    }

    test_util_pub! {
        /// Borrows this engine's Polars plan from a frame.
        ///
        /// # Errors
        ///
        /// When the frame has another owner or stores a different representation.
        fn frame_native<'a>(&self, frame: &'a Frame) -> Result<&'a LazyFrame, HandleError> {
            match frame.payload(self.handle_owner()) {
                Err(HandleError::WrongRepresentation) => frame
                    .payload::<ReaderPlan>(self.handle_owner())
                    .map(|read| &read.plan),
                plan => plan,
            }
        }
    }

    test_util_pub! {
        /// Issues working rows from a native frame and records the estimated visible bytes.
        #[must_use]
        fn working_rows_from_native(&self, rows: DataFrame) -> WorkingRows {
            let estimated_bytes = rows.estimated_size(true);
            WorkingRows::with_payload(self.handle_owner(), rows, estimated_bytes)
        }
    }

    test_util_pub! {
        /// Borrows this engine's Polars rows from a working set.
        ///
        /// # Errors
        ///
        /// When the working set has another owner or stores a different representation.
        fn working_rows_native<'a>(
            &self,
            rows: &'a WorkingRows,
        ) -> Result<&'a DataFrame, HandleError> {
            rows.payload(self.handle_owner())
        }
    }

    /// Borrows this engine's native key window for fixture comparisons.
    ///
    /// # Errors
    ///
    /// When the handle has another owner or stores a different representation.
    #[cfg(feature = "test-util")]
    pub fn table_native<'a>(&self, table: &'a Table) -> Result<&'a WorkingWindow, HandleError> {
        table.payload(self.handle_owner())
    }

    /// Borrows this engine's native Parquet table for fixture comparisons.
    ///
    /// # Errors
    ///
    /// When the handle has another owner or stores a different representation.
    #[cfg(feature = "test-util")]
    pub fn parquet_table_native<'a>(
        &self,
        table: &'a ParquetTable,
    ) -> Result<&'a Stored, HandleError> {
        table.payload(self.handle_owner())
    }
}

impl FrameCache for InProcessEngine {
    fn current_generation(&self) -> Option<FrameCacheGeneration> {
        Some(self.cache_generation().clone())
    }

    fn park_frame(&self, generation: &FrameCacheGeneration, frame: &Frame) -> Option<ParkedFrame> {
        if generation != self.cache_generation() {
            return None;
        }
        self.frame_native(frame).ok()?;
        Some(ParkedFrame::with_payload(
            self.handle_owner(),
            frame.clone(),
        ))
    }

    fn restore_frame(
        &self,
        generation: &FrameCacheGeneration,
        parked: &ParkedFrame,
    ) -> Option<Frame> {
        if generation != self.cache_generation() {
            return None;
        }
        let frame = parked.payload::<Frame>(self.handle_owner()).ok()?;
        self.frame_native(frame).ok()?;
        Some(frame.clone())
    }

    fn with_current_generation(
        &self,
        generation: &FrameCacheGeneration,
        action: &mut dyn FnMut(),
    ) -> Result<bool, EngineError> {
        if generation != self.cache_generation() {
            return Ok(false);
        }
        action();
        Ok(true)
    }
}

impl FrameCaching for InProcessEngine {
    fn frame_cache(&self) -> Option<&dyn FrameCache> {
        Some(self)
    }
}

impl FrameScans for InProcessEngine {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        operation(request, || {
            frame::scan(path, format).map(|frame| self.frame_from_lazy(frame))
        })
    }

    fn read_file(
        &self,
        request: &RequestContext,
        reader: &Call,
        file: &Path,
    ) -> OperationResult<Frame> {
        operation(request, || {
            frame::read(reader, file).map(|plan| self.frame_of_a_reader(plan, file))
        })
    }

    fn empty_frame(&self, request: &RequestContext) -> OperationResult<Frame> {
        operation(request, || Ok(self.frame_from_lazy(frame::empty())))
    }
}

impl FrameSchemas for InProcessEngine {
    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        operation(request, || {
            frame::schema(self.frame_native(frame).map_err(handle_error)?)
        })
    }
}

impl FrameColumns for InProcessEngine {
    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        operation(request, || {
            let frame = self.frame_native(frame).map_err(handle_error)?;
            frame::schema(frame).map(|schema| describe_columns(&schema))
        })
    }
}

impl FrameRows for InProcessEngine {
    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        operation(request, || {
            let file = self.file_of(frame);
            let frame = self.frame_native(frame).map_err(handle_error)?;
            frame::working_until(frame, file, rows, &|| stop() || request.check().is_err())
                .map(|rows| rows.map(|rows| self.working_rows_from_native(rows)))
        })
    }
}

impl DocumentRuns for InProcessEngine {
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        execute_native(self, request, inputs, mode, steps, gate)
    }
}

impl Previews for InProcessEngine {
    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        operation(request, || {
            let rows = self.working_rows_native(rows).map_err(handle_error)?;
            crate::startup::ensure();
            crate::preview::preview_rows(rows).map_err(EngineError::backend)
        })
    }
}

impl InputReads for InProcessEngine {
    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        operation(request, || {
            let file = self.file_of(frame);
            let frame = self
                .frame_native(frame)
                .map_err(|error| InputError::Unreadable(handle_error(error)))?;
            inputs::read_column(self, frame, file, column)
        })
    }

    fn parse_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        text: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        operation(request, || inputs::parse_parameter(dtype, text))
    }

    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        operation(request, || inputs::describe_inputs(self, inputs))
    }
}

impl SampleTables for InProcessEngine {
    fn generate_sample(
        &self,
        request: &RequestContext,
        directory: &Path,
        spec: SampleSpec,
    ) -> OperationResult<Vec<PathBuf>> {
        generate_documents_for_request(request, directory, spec)
    }

    fn load_keys(
        &self,
        request: &RequestContext,
        directory: &Path,
        key_column: &str,
        keys: u32,
    ) -> OperationResult<Table> {
        operation(request, || {
            WorkingWindow::load_keys(directory, key_column, keys)
                .map(|table| Table::with_payload(self.handle_owner(), table))
        })
    }
}

impl StoredTables for InProcessEngine {
    fn open_parquet(
        &self,
        request: &RequestContext,
        directory: &Path,
    ) -> OperationResult<ParquetTable> {
        operation(request, || {
            Stored::open(directory)
                .map(|table| ParquetTable::with_payload(self.handle_owner(), table))
        })
    }

    fn table_metadata(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
    ) -> OperationResult<TableMetadata> {
        operation(request, || {
            let (height, columns) = match table {
                TableRef::WorkingWindow(table) => {
                    let table = table
                        .payload::<WorkingWindow>(self.handle_owner())
                        .map_err(handle_error)?;
                    (table.height(), table.columns())
                }
                TableRef::Stored(table) => {
                    let table = table
                        .payload::<Stored>(self.handle_owner())
                        .map_err(handle_error)?;
                    (table.height(), table.columns())
                }
            };
            Ok(TableMetadata {
                height,
                columns: columns.to_vec(),
            })
        })
    }

    fn block(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
        offset: usize,
        length: usize,
        columns: &[String],
    ) -> OperationResult<Block> {
        operation(request, || match table {
            TableRef::WorkingWindow(table) => table
                .payload::<WorkingWindow>(self.handle_owner())
                .map_err(handle_error)?
                .block(offset, length, columns),
            TableRef::Stored(table) => table
                .payload::<Stored>(self.handle_owner())
                .map_err(handle_error)?
                .block(offset, length, columns),
        })
    }
}

pub(crate) fn handle_error(error: HandleError) -> EngineError {
    EngineError::backend(error)
}

fn operation<T, E>(
    request: &RequestContext,
    perform: impl FnOnce() -> Result<T, E>,
) -> Result<T, QueryError<E>> {
    request.check()?;
    let result = perform();
    request.check()?;
    result.map_err(QueryError::Rejected)
}

#[cfg(test)]
mod tests {
    use polars::prelude::{IntoLazy, col, df};

    use super::*;
    use dageist_engine_contract::{Dtype, Engine};

    fn frame() -> LazyFrame {
        df!("z" => [1_i64, 2, 3], "a" => ["one", "two", "three"])
            .expect("a frame")
            .lazy()
    }

    #[test]
    fn parked_native_frames_preserve_the_owner_and_share_the_original_schema_resolution() {
        let adapter = InProcessEngine::new();
        let alias = adapter.clone();
        let other = InProcessEngine::new();
        let engine: &dyn Engine = &adapter;
        let parking = engine.frame_cache().expect("native frame parking");
        let alias_parking = alias.frame_cache().expect("the logical engine clone");
        let other_parking = other.frame_cache().expect("another logical engine");
        let generation = parking.current_generation().expect("the native generation");
        let other_generation = other_parking
            .current_generation()
            .expect("another generation");
        assert_eq!(alias_parking.current_generation(), Some(generation.clone()));
        assert_ne!(generation, other_generation);

        let original = adapter.frame_from_lazy(frame());
        let parked = parking
            .park_frame(&generation, &original)
            .expect("the native plan can park");
        let restored = alias_parking
            .restore_frame(&generation, &parked)
            .expect("the clone restores it");
        assert!(std::ptr::eq(
            adapter.frame_native(&original).expect("the original plan"),
            alias.frame_native(&restored).expect("the restored plan"),
        ));
        assert!(parking.park_frame(&other_generation, &original).is_none());
        assert!(
            other_parking
                .park_frame(&other_generation, &original)
                .is_none()
        );
        assert!(parking.restore_frame(&other_generation, &parked).is_none());
        assert!(
            other_parking
                .restore_frame(&other_generation, &parked)
                .is_none()
        );

        let wrong_frame = Frame::with_payload(adapter.handle_owner(), ());
        assert!(parking.park_frame(&generation, &wrong_frame).is_none());
        let wrong_parked = ParkedFrame::with_payload(adapter.handle_owner(), wrong_frame);
        assert!(parking.restore_frame(&generation, &wrong_parked).is_none());

        drop(original);
        drop(restored);
        let restored = parking
            .restore_frame(&generation, &parked)
            .expect("the parked plan is retained");
        let schema = engine
            .schema(
                &RequestContext::within(std::time::Duration::from_secs(60)),
                &restored,
            )
            .expect("the restored plan executes");
        assert_eq!(schema.get("z"), Some(&Dtype::Int64));

        let mut calls = 0;
        assert!(
            alias_parking
                .with_current_generation(&generation, &mut || calls += 1)
                .expect("the generation is current")
        );
        assert!(
            !parking
                .with_current_generation(&other_generation, &mut || calls += 1)
                .expect("the generation is foreign")
        );
        assert_eq!(calls, 1);
    }

    #[test]
    fn schema_and_working_rows_follow_the_frame_and_preserve_column_order() {
        let adapter = InProcessEngine::new();
        let engine: &dyn Engine = &adapter;
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let frame = adapter.frame_from_lazy(frame());

        let schema = engine.schema(&request, &frame).expect("the schema");
        assert_eq!(
            schema
                .iter()
                .map(|column| column.name())
                .collect::<Vec<_>>(),
            ["z", "a"],
        );
        assert_eq!(schema.get("a"), Some(&Dtype::String));
        let columns = engine.columns(&request, &frame).expect("the columns");
        assert_eq!(
            columns
                .iter()
                .map(ColumnDescription::dtype)
                .collect::<Vec<_>>(),
            ["Int64", "String"],
        );

        let rows = engine
            .working_rows(&request, &frame, 2, &|| false)
            .expect("working rows")
            .expect("the request continued");
        assert_eq!(
            adapter
                .working_rows_native(&rows)
                .expect("the frame")
                .shape(),
            (2, 2)
        );
        assert!(rows.estimated_bytes() > 0);
        let preview = engine.render_preview(&request, &rows).expect("the preview");
        assert_eq!(
            preview.rows(),
            [
                [Some("1".to_owned()), Some("one".to_owned())].to_vec(),
                [Some("2".to_owned()), Some("two".to_owned())].to_vec(),
            ],
        );
    }

    #[test]
    fn native_failure_cooperative_stop_and_context_cancellation_stay_distinct() {
        let adapter = InProcessEngine::new();
        let engine: &dyn Engine = &adapter;
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let broken = adapter.frame_from_lazy(frame().select([col("unknown")]));

        assert!(matches!(
            engine.schema(&request, &broken),
            Err(QueryError::Rejected(error)) if error.to_string().contains("unknown")
        ));
        assert!(matches!(
            engine.working_rows(&request, &broken, 2, &|| true),
            Ok(None)
        ));
        assert!(matches!(
            engine.working_rows(&request, &broken, 2, &|| {
                request.cancel();
                false
            }),
            Err(QueryError::Engine(error)) if error.is_cancelled()
        ));
    }

    #[test]
    fn a_wrong_owner_or_representation_is_rejected_before_working_row_collection() {
        use std::error::Error;

        let adapter = InProcessEngine::new();
        let foreign = InProcessEngine::new().frame_from_lazy(frame());
        let malformed = Frame::with_payload(adapter.handle_owner(), 42_u32);
        let request = RequestContext::within(std::time::Duration::from_secs(60));

        for (frame, expected) in [
            (foreign, HandleError::ForeignOwner),
            (malformed, HandleError::WrongRepresentation),
        ] {
            let answer = adapter.working_rows(&request, &frame, 2, &|| {
                panic!("a rejected frame must never reach the collection boundary")
            });
            assert!(matches!(
                answer,
                Err(QueryError::Rejected(error))
                    if error.source().and_then(|source| source.downcast_ref::<HandleError>())
                        == Some(&expected)
            ));
        }
    }

    #[test]
    fn binding_questions_keep_the_native_reason_and_request_failure_separate() {
        let adapter = InProcessEngine::new();
        let engine: &dyn Engine = &adapter;
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        assert!(matches!(
            engine.parse_parameter(&request, "Boolean", "yes"),
            Err(QueryError::Rejected(InputError::Unreadable(reason)))
                if reason.to_string() == "\"yes\" is neither true nor false"
        ));
        assert!(matches!(
            engine.read_column(&request, &adapter.frame_from_lazy(frame()), "missing"),
            Err(QueryError::Rejected(InputError::Unreadable(reason)))
                if reason.to_string().starts_with("reading the column: ") && reason.to_string().contains("missing")
        ));
        assert!(
            engine
                .describe_inputs(&request, &Inputs::new())
                .expect("the bindings")
                .is_empty()
        );
        request.cancel();
        assert!(matches!(
            engine.describe_inputs(&request, &Inputs::new()),
            Err(QueryError::Engine(error)) if error.is_cancelled()
        ));
    }
}
