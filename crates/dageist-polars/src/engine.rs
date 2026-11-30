//! The Polars implementation of the engine's frame, table and document operations.

use std::path::{Path, PathBuf};

use dageist_catalog::allowed::describe_columns;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Block, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    Engine, EngineError, FileFormat, Frame, HandleError, InputDescription, InputError, Inputs,
    OperationResult, ParquetTable, Preview, RequestContext, SampleSpec, Scalar, Schema, StepId,
    Table, TableMetadata, TableRef, WorkingRows,
};
use polars::prelude::{DataFrame, LazyFrame};

use crate::execution::execute_native;
use crate::frame;
use crate::inputs;
use crate::questions::InProcessEngine;
use crate::sample::generate_documents_for_request;
use crate::stored::ParquetTable as Stored;
use crate::table::Table as Window;

impl InProcessEngine {
    /// Issues a frame for an existing Polars plan, for native fixtures and adapter use.
    #[must_use]
    pub fn frame_from_lazy(&self, frame: LazyFrame) -> Frame {
        Frame::with_payload(self.handle_owner(), frame)
    }

    /// Borrows this engine's Polars plan from a frame.
    ///
    /// # Errors
    ///
    /// When the frame has another owner or stores a different representation.
    pub fn frame_native<'a>(&self, frame: &'a Frame) -> Result<&'a LazyFrame, HandleError> {
        frame.payload(self.handle_owner())
    }

    /// Issues working rows from a native frame and records the estimated visible bytes.
    #[must_use]
    pub fn working_rows_from_native(&self, rows: DataFrame) -> WorkingRows {
        let estimated_bytes = rows.estimated_size(true);
        WorkingRows::with_payload(self.handle_owner(), rows, estimated_bytes)
    }

    /// Borrows this engine's Polars rows from a working set.
    ///
    /// # Errors
    ///
    /// When the working set has another owner or stores a different representation.
    pub fn working_rows_native<'a>(
        &self,
        rows: &'a WorkingRows,
    ) -> Result<&'a DataFrame, HandleError> {
        rows.payload(self.handle_owner())
    }

    /// Borrows this engine's native key window for fixture comparisons.
    ///
    /// # Errors
    ///
    /// When the handle has another owner or stores a different representation.
    pub fn table_native<'a>(&self, table: &'a Table) -> Result<&'a Window, HandleError> {
        table.payload(self.handle_owner())
    }

    /// Borrows this engine's native Parquet table for fixture comparisons.
    ///
    /// # Errors
    ///
    /// When the handle has another owner or stores a different representation.
    pub fn parquet_table_native<'a>(
        &self,
        table: &'a ParquetTable,
    ) -> Result<&'a Stored, HandleError> {
        table.payload(self.handle_owner())
    }
}

impl Engine for InProcessEngine {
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

    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        operation(request, || {
            frame::schema(self.frame_native(frame).map_err(handle_error)?)
        })
    }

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

    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        operation(request, || {
            let frame = self.frame_native(frame).map_err(handle_error)?;
            frame::working_until(frame, rows, &|| stop() || request.check().is_err())
                .map(|rows| rows.map(|rows| self.working_rows_from_native(rows)))
        })
    }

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

    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        operation(request, || {
            let frame = self
                .frame_native(frame)
                .map_err(|error| InputError::Unreadable(handle_error(error)))?;
            inputs::read_column(self, frame, column)
        })
    }

    fn read_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        text: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        operation(request, || inputs::read_parameter(dtype, text))
    }

    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        operation(request, || inputs::describe_inputs(self, inputs))
    }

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
            Window::load_keys(directory, key_column, keys)
                .map(|table| Table::with_payload(self.handle_owner(), table))
        })
    }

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
                TableRef::Window(table) => {
                    let table = table
                        .payload::<Window>(self.handle_owner())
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
            TableRef::Window(table) => table
                .payload::<Window>(self.handle_owner())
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
    use dageist_engine_contract::Dtype;

    fn frame() -> LazyFrame {
        df!("z" => [1_i64, 2, 3], "a" => ["one", "two", "three"])
            .expect("a frame")
            .lazy()
    }

    #[test]
    fn schema_and_working_rows_use_the_plan_and_preserve_column_order() {
        let adapter = InProcessEngine::new();
        let engine: &dyn Engine = &adapter;
        let request = RequestContext::local();
        let frame = adapter.frame_from_lazy(frame());

        let schema = engine.schema(&request, &frame).expect("the schema");
        assert_eq!(
            schema.iter().map(|field| field.name()).collect::<Vec<_>>(),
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
        let request = RequestContext::local();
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
        let request = RequestContext::local();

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
        let request = RequestContext::local();
        assert!(matches!(
            engine.read_parameter(&request, "Boolean", "yes"),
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
