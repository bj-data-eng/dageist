//! Commands that open the sample table and serve blocks of it to the view.
//!
//! The engine owns the table. The view can look at it two ways: as a working
//! window of whole keys held in memory, or as the stored result, read from
//! its Parquet files one block at a time. These commands hold whichever is
//! open between calls, report its shape as a serializable view and answer
//! blocks as the raw bytes of a frame: the number of each row and a report of
//! the block, written as text here, and then the block's Arrow IPC stream, which
//! the view reads. The frame is in
//! [the reference](../../../docs/reference.md#the-block-frame).
//!
//! The commands are thin: the functions beside them answer, so that a host
//! other than Tauri can serve the same views.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use dageist_editor::document::RunError;
use dageist_engine_client::EngineClient;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::sample::{DOCUMENT_COLUMNS, documents_generated};
use dageist_engine_contract::{ColumnInfo, EngineError};
use dageist_engine_contract::{Engine, ParquetTable, SampleSpec, Table, TableRef};
use dageist_engine_contract::{RequestContext, limits};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, Runtime};

use crate::block::frame;
use crate::budget::Work;
use crate::figures::{elapsed, quantity};
use crate::graph::Workspace;

/// The sample generated on first use: about two million rows of 300 columns,
/// roughly 2 GB of Parquet.
const SAMPLE: SampleSpec = SampleSpec {
    keys: 400_000,
    filler_columns: 292,
};
// The engine refuses a sample past its limits, so the application's own must be within them.
const _: () = assert!(
    SAMPLE.keys <= limits::MAX_SAMPLE_KEYS
        && SAMPLE.filler_columns <= limits::MAX_SAMPLE_FILLER_COLUMNS
);
/// The column whose values are kept whole in a working window.
const KEY_COLUMN: &str = "document_id";

/// The table the view is looking at.
#[derive(Debug)]
enum Opened {
    /// Whole keys held in memory.
    Window {
        directory: PathBuf,
        keys: u32,
        table: Table,
    },
    /// The stored result, read from its Parquet files on demand.
    Stored {
        directory: PathBuf,
        table: ParquetTable,
    },
}

impl Opened {
    fn table_ref(&self) -> TableRef<'_> {
        match self {
            Self::Window { table, .. } => TableRef::Window(table),
            Self::Stored { table, .. } => TableRef::Stored(table),
        }
    }

    fn reopen(&self, worker: &EngineClient, request: &RequestContext) -> Result<Self, ErrorView> {
        Ok(match self {
            Self::Window {
                directory,
                keys,
                table,
            } => Self::Window {
                table: worker.reopen_keys(request, table, directory, KEY_COLUMN, *keys)?,
                directory: directory.clone(),
                keys: *keys,
            },
            Self::Stored { directory, table } => Self::Stored {
                table: worker.reopen_parquet(request, table, directory)?,
                directory: directory.clone(),
            },
        })
    }

    /// The table's shape, which it took `opened` to open.
    fn view(
        &self,
        engine: &dyn Engine,
        request: &RequestContext,
        opened: Duration,
    ) -> Result<TableView, ErrorView> {
        let metadata = engine
            .table_metadata(request, self.table_ref())
            .map_err(ErrorView::from)?;
        Ok(TableView::new(metadata.height, &metadata.columns, opened))
    }
}

/// One successful selection. Changing its worker lease does not change its identity.
#[derive(Debug)]
struct Selection {
    bound: Mutex<Arc<Opened>>,
}

/// What keeps the open table readable across a restart of the engine.
#[derive(Debug)]
enum Lease {
    /// The supervised worker, which the open table is checked against and reopened through when
    /// it was restarted.
    Worker(Arc<EngineClient>),
    /// No worker: an engine that a test supplies, whose table is never lost.
    #[cfg(test)]
    Unsupervised,
}

impl Lease {
    const fn worker(&self) -> Option<&Arc<EngineClient>> {
        match self {
            Self::Worker(worker) => Some(worker),
            #[cfg(test)]
            Self::Unsupervised => None,
        }
    }
}

/// The table the view has open, if any.
#[derive(Debug)]
pub struct OpenTable {
    lease: Lease,
    selection: Mutex<Option<Arc<Selection>>>,
}

#[cfg(test)]
impl Default for OpenTable {
    fn default() -> Self {
        Self {
            lease: Lease::Unsupervised,
            selection: Mutex::default(),
        }
    }
}

impl OpenTable {
    /// No table open, read through `worker`.
    pub(crate) fn new(worker: Arc<EngineClient>) -> Self {
        Self {
            lease: Lease::Worker(worker),
            selection: Mutex::default(),
        }
    }

    fn replace(&self, table: Opened) -> Result<(), ErrorView> {
        let prior = {
            let mut selection = self
                .selection
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(worker) = self.lease.worker() {
                worker.check_current_table(table.table_ref())?;
            }
            selection.replace(Arc::new(Selection {
                bound: Mutex::new(Arc::new(table)),
            }))
        };
        drop(prior);
        Ok(())
    }

    fn current(&self) -> Option<Arc<Selection>> {
        self.selection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn grant(
        &self,
        selection: &Arc<Selection>,
        request: &RequestContext,
    ) -> Result<Arc<Opened>, ErrorView> {
        // Only reads of this selection can wait for its reopen. An explicit selection
        // or a block already in flight never waits on this lock.
        let mut table = selection
            .bound
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.check_selection(selection, None)?;
        if let Some(worker) = self.lease.worker() {
            match worker.check_current_table(table.table_ref()) {
                Ok(()) => {}
                Err(QueryError::Engine(_)) => {
                    let fresh = table.reopen(worker, request)?;
                    self.check_selection(selection, Some(&fresh))?;
                    *table = Arc::new(fresh);
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(Arc::clone(&table))
    }

    fn check_selection(
        &self,
        selection: &Arc<Selection>,
        table: Option<&Opened>,
    ) -> Result<(), ErrorView> {
        let current = self
            .selection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !current
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, selection))
        {
            return Err(ErrorView::of(
                ErrorKind::Stale,
                "the open table changed while reading its block",
            ));
        }
        if let (Some(worker), Some(table)) = (self.lease.worker(), table) {
            worker.check_current_table(table.table_ref())?;
        }
        Ok(())
    }
}

/// One column of the open table, as presented to the view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnView {
    name: String,
    data_type: String,
    numeric: bool,
}

/// The figures of the open table, written as text for the view to show as they
/// are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FiguresView {
    rows: String,
    columns: String,
    opened: String,
}

/// The shape of the open table, as presented to the view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableView {
    rows: usize,
    columns: Vec<ColumnView>,
    figures: FiguresView,
}

impl TableView {
    fn new(rows: usize, columns: &[ColumnInfo], opened: Duration) -> Self {
        Self {
            rows,
            columns: columns
                .iter()
                .map(|column| ColumnView {
                    name: column.name.clone(),
                    data_type: column.data_type.clone(),
                    numeric: column.numeric,
                })
                .collect(),
            figures: FiguresView {
                rows: quantity(rows, "row", "rows"),
                columns: quantity(columns.len(), "column", "columns"),
                opened: elapsed(opened),
            },
        }
    }
}

/// What a failed command ended in, a closed list the view decides on instead
/// of reading the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// The document has no step of the name asked for.
    NoSuchStep,
    /// A step before the one asked for was refused, so the one asked for was
    /// not run.
    NotRun,
    /// The step asked for was refused.
    Refused,
    /// More was asked for than the window of a command holds.
    Limit,
    /// The document is at another revision than the one the request was made for.
    Stale,
    /// The request names an entry or a parameter the catalogue lacks, or a way
    /// down to an expression that starts at no position of a step. A position
    /// or a dtype that the engine has no word for is not an argument at all, and
    /// Tauri and the bridge refuse it as one.
    UnknownName,
    /// Anything else: the command could not do what it was asked.
    Failed,
    /// The command failed because the engine stopped, or a handle it held belonged to an
    /// engine that ended. Asking the engine to start again, or asking again, can succeed.
    EngineStopped,
    /// The command failed because the engine ran out of memory: the worker passed the memory it
    /// is launched to stop at, and ended. Asking the engine to start again can succeed, and the
    /// same work can run out of memory again.
    EngineOutOfMemory,
    /// The command failed because Polars panicked on it. The worker answered with Polars'
    /// message and finished, and the next request meets another, so there is nothing to start
    /// again: the same work panics Polars again, and only a person asks it again.
    EnginePanicked,
    /// The engine cannot be started: it is incompatible with the application, or lacks what the
    /// application needs. Asking again cannot help.
    EngineUnavailable,
}

#[cfg(test)]
impl ErrorKind {
    /// Every kind, in the order the contract lists them, for the vocabulary
    /// snapshot.
    pub(crate) const ALL: [Self; 11] = [
        Self::NoSuchStep,
        Self::NotRun,
        Self::Refused,
        Self::Limit,
        Self::Stale,
        Self::UnknownName,
        Self::Failed,
        Self::EngineStopped,
        Self::EngineOutOfMemory,
        Self::EnginePanicked,
        Self::EngineUnavailable,
    ];
}

/// A failed command, as presented to the view: its kind, and the message that
/// says what went wrong in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorView {
    kind: ErrorKind,
    message: String,
}

impl ErrorView {
    /// A failure of no particular kind.
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self::of(ErrorKind::Failed, message)
    }

    /// A failure of `kind`.
    pub(crate) fn of(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub(crate) fn with_context(mut self, operation: &str) -> Self {
        self.message = format!("{operation}: {}", self.message);
        self
    }
}

impl From<QueryError<EngineError>> for ErrorView {
    fn from(error: QueryError<EngineError>) -> Self {
        match error {
            QueryError::Rejected(error) => {
                let kind = if error.limit().is_some() {
                    ErrorKind::Limit
                } else {
                    ErrorKind::Failed
                };
                Self::of(kind, error.to_string())
            }
            QueryError::Engine(error) => error.into(),
        }
    }
}

impl From<EngineError> for ErrorView {
    fn from(error: EngineError) -> Self {
        Self::from(&error)
    }
}

impl From<&EngineError> for ErrorView {
    fn from(error: &EngineError) -> Self {
        Self::of(engine_error_kind(error), error.to_string())
    }
}

impl From<RunError> for ErrorView {
    fn from(error: RunError) -> Self {
        let kind = match &error {
            RunError::Planning(_) => ErrorKind::Failed,
            RunError::Engine(error) => engine_error_kind(error),
        };
        Self::of(kind, format!("running the document: {error}"))
    }
}

fn engine_error_kind(error: &EngineError) -> ErrorKind {
    if error.limit().is_some() {
        ErrorKind::Limit
    } else if error.is_out_of_memory() {
        ErrorKind::EngineOutOfMemory
    } else if error.is_panicked() {
        ErrorKind::EnginePanicked
    } else if error.is_engine_ended() {
        ErrorKind::EngineStopped
    } else if error.is_unavailable() {
        ErrorKind::EngineUnavailable
    } else {
        ErrorKind::Failed
    }
}

/// Lets one command at a time check for the sample and generate it, so two
/// commands arriving together never write it at once or read it half written.
#[derive(Debug, Default)]
pub struct SampleGate {
    generating: Mutex<()>,
}

impl SampleGate {
    /// Generates the sample into `directory` unless it is already there.
    fn ensure(
        &self,
        engine: &dyn Engine,
        request: &RequestContext,
        directory: &Path,
        spec: SampleSpec,
    ) -> Result<(), ErrorView> {
        let _held = self
            .generating
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !documents_generated(directory) {
            engine
                .generate_sample(request, directory, spec)
                .map_err(ErrorView::from)?;
        }
        Ok(())
    }
}

/// Loads a working window of `keys` whole keys from the sample in `directory`.
fn open_window(
    engine: &dyn Engine,
    request: &RequestContext,
    gate: &SampleGate,
    directory: &Path,
    spec: SampleSpec,
    keys: u32,
) -> Result<Opened, ErrorView> {
    gate.ensure(engine, request, directory, spec)?;
    engine
        .load_keys(request, directory, KEY_COLUMN, keys)
        .map(|table| Opened::Window {
            directory: directory.to_owned(),
            keys,
            table,
        })
        .map_err(ErrorView::from)
}

/// Opens the whole sample in `directory` where it is stored.
fn open_stored(
    engine: &dyn Engine,
    request: &RequestContext,
    gate: &SampleGate,
    directory: &Path,
    spec: SampleSpec,
) -> Result<Opened, ErrorView> {
    gate.ensure(engine, request, directory, spec)?;
    engine
        .open_parquet(request, directory)
        .map(|table| Opened::Stored {
            directory: directory.to_owned(),
            table,
        })
        .map_err(ErrorView::from)
}

/// Where the sample table is stored and how big it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    directory: PathBuf,
    spec: SampleSpec,
}

impl Sample {
    /// The sample table of `spec` kept in `directory`.
    pub const fn new(directory: PathBuf, spec: SampleSpec) -> Self {
        Self { directory, spec }
    }

    /// The sample the application serves, kept in the folder of `cache` that its
    /// size names, so that a different size gets its own folder.
    pub fn in_cache(cache: &Path) -> Self {
        let columns = DOCUMENT_COLUMNS.len() + usize::from(SAMPLE.filler_columns);
        let name = format!("documents-{}-keys-{columns}-columns", SAMPLE.keys);
        Self::new(cache.join(name), SAMPLE)
    }

    /// The folder the sample is kept in.
    #[cfg(test)]
    pub(crate) fn directory(&self) -> &Path {
        &self.directory
    }

    /// The sample the application serves, kept in its Tauri application cache.
    fn of_app<R: Runtime>(app: &AppHandle<R>) -> Result<Self, ErrorView> {
        let cache = app
            .path()
            .app_cache_dir()
            .map_err(|error| ErrorView::new(format!("finding the application cache: {error}")))?;
        Ok(Self::in_cache(&cache))
    }
}

fn show(
    engine: &dyn Engine,
    request: &RequestContext,
    open: &OpenTable,
    table: Opened,
    opened: Duration,
) -> Result<TableView, ErrorView> {
    let view = table.view(engine, request, opened)?;
    open.replace(table)?;
    Ok(view)
}

/// Opens a working window of `keys` whole keys of `sample`, held in memory,
/// keeps it open in `open` and reports its shape. A window holds at most
/// [`limits::MAX_WINDOW_KEYS`].
///
/// The first call generates the sample.
pub fn sample_window_view(
    engine: &dyn Engine,
    gate: &SampleGate,
    open: &OpenTable,
    sample: &Sample,
    keys: u32,
) -> Result<TableView, ErrorView> {
    let started = Instant::now();
    limits::check_window_keys(keys)?;
    let request = Work::OpenTable.request();
    let table = open_window(engine, &request, gate, &sample.directory, sample.spec, keys)?;
    show(engine, &request, open, table, started.elapsed())
}

/// Opens the whole of `sample` where it is stored, without loading it, keeps
/// it open in `open` and reports its shape.
///
/// The first call generates the sample.
pub fn sample_result_view(
    engine: &dyn Engine,
    gate: &SampleGate,
    open: &OpenTable,
    sample: &Sample,
) -> Result<TableView, ErrorView> {
    let started = Instant::now();
    let request = Work::OpenTable.request();
    let table = open_stored(engine, &request, gate, &sample.directory, sample.spec)?;
    show(engine, &request, open, table, started.elapsed())
}

#[cfg(all(test, unix))]
thread_local! {
    static BEFORE_BLOCK_PUBLICATION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(all(test, unix))]
pub(crate) fn before_next_block_publication(action: impl FnOnce() + 'static) {
    BEFORE_BLOCK_PUBLICATION.with(|slot| {
        assert!(slot.replace(Some(Box::new(action))).is_none());
    });
}

/// Returns `length` rows of the table open in `open` starting at `offset`,
/// limited to `columns`, as the bytes of a frame: the number of each row and a
/// report of the block, and the block as an Arrow IPC stream of text. A block
/// holds at most [`limits::MAX_BLOCK_ROWS`] rows.
pub fn table_block_bytes(
    engine: &dyn Engine,
    open: &OpenTable,
    offset: usize,
    length: usize,
    columns: &[String],
) -> Result<Vec<u8>, ErrorView> {
    limits::check_block_rows(length)?;
    let selection = open
        .current()
        .ok_or_else(|| ErrorView::new("no table is open"))?;
    let request = Work::ReadBlock.request();
    let table = open.grant(&selection, &request)?;
    let started = Instant::now();
    let block = engine
        .block(&request, table.table_ref(), offset, length, columns)
        .map_err(ErrorView::from)?;
    let built = started.elapsed();
    let bytes = frame(offset, &block, built)?;
    #[cfg(all(test, unix))]
    if let Some(action) = BEFORE_BLOCK_PUBLICATION.with(std::cell::RefCell::take) {
        action();
    }
    open.check_selection(&selection, Some(&table))?;
    Ok(bytes)
}

/// Opens a working window of `keys` whole keys of the sample table, held in
/// memory, and reports its shape. A window holds at most [`limits::MAX_WINDOW_KEYS`].
///
/// The first call generates the sample into the application cache.
#[tauri::command]
pub async fn open_sample_window<R: Runtime>(
    app: AppHandle<R>,
    keys: u32,
) -> Result<TableView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        let gate = app.state::<SampleGate>();
        let open = app.state::<OpenTable>();
        sample_window_view(
            workspace.engine(),
            &gate,
            &open,
            &Sample::of_app(&app)?,
            keys,
        )
    })
    .await
}

/// Opens the whole sample table where it is stored, without loading it, and
/// reports its shape.
///
/// The first call generates the sample into the application cache.
#[tauri::command]
pub async fn open_sample_result<R: Runtime>(app: AppHandle<R>) -> Result<TableView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        let gate = app.state::<SampleGate>();
        let open = app.state::<OpenTable>();
        sample_result_view(workspace.engine(), &gate, &open, &Sample::of_app(&app)?)
    })
    .await
}

/// Returns `length` rows of the open table starting at `offset`, limited to
/// `columns`, as the raw bytes of a frame: the number of each row and a report of
/// the block, and the block as an Arrow IPC stream of text. A block holds at most
/// [`limits::MAX_BLOCK_ROWS`] rows.
#[tauri::command]
pub async fn table_block<R: Runtime>(
    app: AppHandle<R>,
    offset: usize,
    length: usize,
    columns: Vec<String>,
) -> Result<Response, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        let open = app.state::<OpenTable>();
        Ok(Response::new(table_block_bytes(
            workspace.engine(),
            &open,
            offset,
            length,
            &columns,
        )?))
    })
    .await
}

#[cfg(test)]
mod tests;
