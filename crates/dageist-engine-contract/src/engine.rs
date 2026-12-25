//! The operations an engine offers, as capabilities that code requires one by one.

use std::path::{Path, PathBuf};

use crate::polars::QueryError;
use crate::{
    Block, Call, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    EngineError, FileFormat, Frame, FrameCacheGeneration, InputDescription, InputError, Inputs,
    ParkedFrame, ParquetTable, Preview, RequestContext, SampleSpec, Scalar, Schema, StepId, Table,
    TableMetadata, TableRef, WorkingRows,
};

/// The outcome of a table or document operation.
///
/// Ordinary request and data errors are [rejections](QueryError::Rejected). Failure to complete
/// a request, including expiry and explicit cancellation, is an [engine error](QueryError::Engine).
/// Every capability reports its failures this way.
pub type OperationResult<T> = Result<T, QueryError<EngineError>>;

/// Local access to frames held by a worked-result cache.
///
/// These operations do not start or call an engine process. A parked frame does
/// not keep an idle engine running. The engine authenticates its generation
/// and issuer before allowing a frame to be restored.
pub trait FrameCache: Send + Sync {
    /// Returns the current identity, if a generation is available locally.
    fn current_generation(&self) -> Option<FrameCacheGeneration>;

    /// Parks `frame` if it belongs to this engine's current `generation` and can be reused.
    fn park_frame(&self, generation: &FrameCacheGeneration, frame: &Frame) -> Option<ParkedFrame>;

    /// Restores a frame owned by the current `generation`, or returns a cache miss.
    fn restore_frame(
        &self,
        generation: &FrameCacheGeneration,
        parked: &ParkedFrame,
    ) -> Option<Frame>;

    /// Runs `action` once while `generation` remains current, returning whether it ran.
    ///
    /// The action may update local cache state. It must not reenter the engine or drop an
    /// engine lease while the generation is held. Release displaced entries after this call.
    ///
    /// # Errors
    ///
    /// Returns the engine failure when this engine recognizes the supplied generation as
    /// retired by a failure. An unrelated or cleanly retired generation returns `Ok(false)`.
    fn with_current_generation(
        &self,
        generation: &FrameCacheGeneration,
        action: &mut dyn FnMut(),
    ) -> Result<bool, EngineError>;
}

/// Plans the frames that a graph's walk starts from: a scan of a source's file, the scan of a
/// reader of a file, and an empty table.
pub trait FrameScans {
    /// Plans a scan of the one file at the supplied native path without collecting rows.
    ///
    /// No character of the path is read as a pattern, and a path that names a folder is refused.
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame>;

    /// Plans the scan of the one file at `file`, an absolute native path, by `reader`, a call of a
    /// reader entry of the catalogue, and resolves its schema without collecting rows. The call's
    /// own path is not read: the caller resolves it to `file`.
    ///
    /// The file is opened and the engine reads the opened file, so that no character of the path
    /// is read as a pattern, and a file replaced after the open changes no row. A path that names
    /// no regular file is refused before Polars is asked.
    fn read_file(
        &self,
        request: &RequestContext,
        reader: &Call,
        file: &Path,
    ) -> OperationResult<Frame>;

    /// Plans an empty table, of zero columns and zero rows, as `pl.LazyFrame()` gives: the table
    /// of a query that starts empty.
    fn empty_frame(&self, request: &RequestContext) -> OperationResult<Frame>;
}

/// Resolves the ordered schema of a frame.
pub trait FrameSchemas {
    /// Resolves the plan's ordered schema without collecting rows.
    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema>;
}

/// Resolves the columns of a frame as the editor shows them.
pub trait FrameColumns {
    /// Resolves the columns and dtype names shown by the editor.
    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>>;
}

/// Collects the rows the editor works on.
pub trait FrameRows {
    /// Materializes up to the requested number of rows for the editor.
    ///
    /// A cooperative stop before native collection returns None. An explicit request
    /// cancellation or deadline produces an engine error.
    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>>;
}

/// Runs a step document.
pub trait DocumentRuns {
    /// Executes one document transaction, asking the editor gate before each step.
    ///
    /// A cooperative stop discards the transaction and returns None.
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>>;
}

/// Formats collected rows for display.
pub trait Previews {
    /// Formats collected preview rows, preserving their columns and display values.
    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview>;
}

/// Reads the values a document's inputs are bound to.
pub trait InputReads {
    /// Reads a column of a bound frame as a list of its values.
    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>>;

    /// Reads a parameter's string as a value of the specified dtype.
    fn parse_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        string: &str,
    ) -> Result<Scalar, QueryError<InputError>>;

    /// Describes the named bindings, including first values for connected lists.
    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>>;
}

/// Writes the generated sample and loads its keys.
pub trait SampleTables {
    /// Writes the sample to the directory and returns the generated paths.
    fn generate_sample(
        &self,
        request: &RequestContext,
        directory: &Path,
        spec: SampleSpec,
    ) -> OperationResult<Vec<PathBuf>>;

    /// Loads every row of the first requested distinct values of the key column.
    fn load_keys(
        &self,
        request: &RequestContext,
        directory: &Path,
        key_column: &str,
        keys: u32,
    ) -> OperationResult<Table>;
}

/// Reads stored tables by metadata and by block, without materializing them whole.
pub trait StoredTables {
    /// Opens a stored Parquet table without materializing its rows.
    fn open_parquet(
        &self,
        request: &RequestContext,
        directory: &Path,
    ) -> OperationResult<ParquetTable>;

    /// Reads the table's dimensions and column metadata.
    fn table_metadata(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
    ) -> OperationResult<TableMetadata>;

    /// Reads a row range and the selected columns as an Arrow IPC block of strings.
    fn block(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
        offset: usize,
        length: usize,
        columns: &[String],
    ) -> OperationResult<Block>;
}

/// Offers local frame parking when an engine supports worked-result caching.
pub trait FrameCaching {
    /// Provides local frame parking, or None when this engine does not cache frames.
    fn frame_cache(&self) -> Option<&dyn FrameCache> {
        None
    }
}

/// What working a graph out asks of an engine: reading a file or a parameter, a frame's columns,
/// running a document, collecting rows, previewing and parking frames.
///
/// It is part of [`Engine`], and the graph's walk and its preparations take it and no more.
pub trait GraphEngine:
    FrameScans
    + FrameColumns
    + FrameRows
    + DocumentRuns
    + Previews
    + InputReads
    + FrameCaching
    + Send
    + Sync
{
}

impl<T> GraphEngine for T where
    T: FrameScans
        + FrameColumns
        + FrameRows
        + DocumentRuns
        + Previews
        + InputReads
        + FrameCaching
        + Send
        + Sync
        + ?Sized
{
}

/// An engine that offers every neutral capability, whichever dataframe library answers them.
///
/// It is the composition of the capability traits above, implemented by every type that
/// implements all of them. Code requires the capabilities it uses, and takes an `Engine` only
/// when it uses them all. The questions only Polars answers are not part of it: an engine that
/// answers them is a [`PolarsEngine`](crate::polars::PolarsEngine).
pub trait Engine: GraphEngine + FrameSchemas + SampleTables + StoredTables {}

impl<T> Engine for T where T: GraphEngine + FrameSchemas + SampleTables + StoredTables + ?Sized {}
