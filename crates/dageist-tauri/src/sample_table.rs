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
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use dageist_engine_contract::Block;
    use dageist_engine_contract::RequestContext;
    use dageist_engine_contract::SampleSpec;
    use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
    use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewWindow, WebviewWindowBuilder};

    use super::{
        ErrorKind, ErrorView, OpenTable, Opened, Sample, SampleGate, sample_result_view,
        sample_window_view,
    };
    use crate::block::frame;
    use crate::graph::Workspace;
    use crate::test_support::split_block;

    const REFRESH: &str = "DAGEIST_REFRESH_TABLE_SNAPSHOTS";
    const REFRESH_COMMAND: &str = "cargo test --offline --locked -p dageist-tauri sample_table::tests::the_snapshots_are_what_the_commands_return";

    const SMALL: SampleSpec = SampleSpec {
        keys: 40,
        filler_columns: 4,
    };
    const SMALL_COLUMNS: usize = dageist_engine_contract::sample::DOCUMENT_COLUMNS.len() + 4;

    struct SampleDirectory {
        root: PathBuf,
        path: PathBuf,
    }

    impl SampleDirectory {
        fn empty(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("dageist-tauri-{}-{name}", std::process::id()));
            fs::create_dir(&root).expect("an owned temporary root");
            let path = root.join("published");
            Self { root, path }
        }
    }

    impl Drop for SampleDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn open_window(
        gate: &SampleGate,
        directory: &Path,
        spec: SampleSpec,
        keys: u32,
    ) -> Result<Opened, ErrorView> {
        super::open_window(
            crate::test_support::fixture_engine().as_ref(),
            &RequestContext::within(std::time::Duration::from_secs(60)),
            gate,
            directory,
            spec,
            keys,
        )
    }

    fn open_stored(
        gate: &SampleGate,
        directory: &Path,
        spec: SampleSpec,
    ) -> Result<Opened, ErrorView> {
        super::open_stored(
            crate::test_support::fixture_engine().as_ref(),
            &RequestContext::within(std::time::Duration::from_secs(60)),
            gate,
            directory,
            spec,
        )
    }

    fn native_block(table: &Opened, offset: usize, length: usize, columns: &[String]) -> Block {
        let engine = crate::test_support::fixture_engine();
        match table {
            Opened::Window { table, .. } => engine
                .table_native(table)
                .expect("the fixture engine owns the window")
                .block(offset, length, columns),
            Opened::Stored { table, .. } => engine
                .parquet_table_native(table)
                .expect("the fixture engine owns the stored table")
                .block(offset, length, columns),
        }
        .expect("the native table returns its block")
    }

    fn workspace() -> Workspace {
        Workspace::of(
            dageist::Session::new(1),
            crate::test_support::fixture_engine().clone(),
        )
    }

    fn rows_and_columns(table: &Opened) -> (u64, Vec<serde_json::Value>) {
        let view = table
            .view(
                crate::test_support::fixture_engine().as_ref(),
                &RequestContext::within(std::time::Duration::from_secs(60)),
                Duration::from_millis(12),
            )
            .expect("the engine gives the table metadata");
        let view = serde_json::to_value(view).expect("the view serializes");
        (
            view["rows"].as_u64().expect("a row count"),
            view["columns"].as_array().expect("a column list").clone(),
        )
    }

    fn webview(table: Option<Opened>) -> WebviewWindow<MockRuntime> {
        let open = OpenTable::default();
        if let Some(table) = table {
            open.replace(table)
                .expect("the fixture selects the native table");
        }
        let app = mock_builder()
            .manage(open)
            .manage(workspace())
            .invoke_handler(tauri::generate_handler![super::table_block])
            .build(mock_context(noop_assets()))
            .expect("the mock application builds");
        WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
            .build()
            .expect("the mock window builds")
    }

    fn block_request(arguments: serde_json::Value) -> InvokeRequest {
        InvokeRequest {
            cmd: "table_block".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("a valid origin"),
            body: InvokeBody::Json(arguments),
            headers: tauri::http::HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        }
    }

    #[test]
    fn empty_directory_gets_a_sample_and_a_window_of_whole_keys() {
        let sample = SampleDirectory::empty("generate");

        let table =
            open_window(&SampleGate::default(), &sample.path, SMALL, 10).expect("the window opens");

        let (rows, columns) = rows_and_columns(&table);
        assert_eq!(columns.len(), SMALL_COLUMNS);
        assert_eq!(
            columns[0],
            serde_json::json!({ "name": "document_id", "dataType": "str", "numeric": false })
        );
        // Ten keys of two to eight step rows each.
        assert!((20..=80).contains(&rows), "{rows} rows for ten keys");
    }

    #[test]
    fn stored_result_reports_every_row_of_the_sample() {
        let sample = SampleDirectory::empty("stored");

        let table =
            open_stored(&SampleGate::default(), &sample.path, SMALL).expect("the result opens");

        let (rows, columns) = rows_and_columns(&table);
        assert_eq!(columns.len(), SMALL_COLUMNS);
        // Forty keys of two to eight step rows each.
        assert!((80..=320).contains(&rows), "{rows} rows for forty keys");
    }

    #[test]
    fn existing_sample_is_opened_without_being_rewritten() {
        let sample = SampleDirectory::empty("reuse");
        open_window(&SampleGate::default(), &sample.path, SMALL, 5)
            .expect("the sample is generated");
        let file = sample.path.join("documents-0000.parquet");
        let written = fs::metadata(&file)
            .and_then(|metadata| metadata.modified())
            .expect("the sample file has a modification time");

        // A different size would produce different files if it were generated.
        let bigger = SampleSpec {
            keys: 400,
            filler_columns: 9,
        };
        let table =
            open_stored(&SampleGate::default(), &sample.path, bigger).expect("the sample reopens");

        let reopened = fs::metadata(&file)
            .and_then(|metadata| metadata.modified())
            .expect("the sample file still exists");
        assert_eq!(reopened, written);
        assert_eq!(rows_and_columns(&table).1.len(), SMALL_COLUMNS);
    }

    /// Checks that `text` is the size `bytes` as a block's report writes it: the bytes
    /// themselves below a kilobyte of 1,024 bytes, and the kilobytes to one decimal below a
    /// megabyte. The decimal may be rounded either way, so it is held to within half a tenth.
    fn assert_size(text: &str, bytes: usize) {
        if let Some(whole) = text.strip_suffix(" B") {
            assert_eq!(whole.parse::<usize>().expect("a whole number"), bytes);
            return;
        }
        let kilobytes: f64 = text
            .strip_suffix(" KB")
            .unwrap_or_else(|| panic!("{text:?} is not a size in bytes or kilobytes"))
            .parse()
            .expect("a number of kilobytes");
        assert!(bytes >= 1024, "{text:?} for {bytes} bytes");
        assert!(
            (bytes as f64 / 1024.0 - kilobytes).abs() <= 0.05 + 1e-9,
            "{text:?} is not {bytes} bytes to a tenth of a kilobyte"
        );
    }

    /// Checks a block's report: its rows and columns, the size of its Arrow
    /// bytes, and a time that ends in a unit.
    fn assert_report(report: &serde_json::Value, rows: &str, columns: &str, arrow: usize) {
        let report = report.as_str().expect("a report is text");
        let counts = format!("{rows} × {columns} · ");
        let rest = report
            .strip_prefix(&counts)
            .unwrap_or_else(|| panic!("{report:?} does not start with {counts:?}"));
        let (size, time) = rest
            .split_once(" · built in ")
            .unwrap_or_else(|| panic!("{report:?} does not say how long it was built in"));
        assert_size(size, arrow);
        assert!(
            ["µs", "ms", " s"].iter().any(|unit| time.ends_with(unit)),
            "{time:?} is not a time"
        );
    }

    fn block_of(response: Result<InvokeResponseBody, serde_json::Value>) -> Vec<u8> {
        match response {
            Ok(InvokeResponseBody::Raw(bytes)) => bytes,
            other => panic!("expected raw bytes, got {other:?}"),
        }
    }

    #[test]
    fn block_command_answers_a_window_block_with_its_row_numbers_and_arrow_bytes() {
        let sample = SampleDirectory::empty("window-block");
        let table =
            open_window(&SampleGate::default(), &sample.path, SMALL, 10).expect("the window opens");
        let columns = ["document_id".to_owned(), "timestamp".to_owned()];
        let expected = native_block(&table, 3, 7, &columns);

        let response = tauri::test::get_ipc_response(
            &webview(Some(table)),
            block_request(serde_json::json!({
                "offset": 3,
                "length": 7,
                "columns": columns,
            })),
        );

        let bytes = block_of(response);
        let (header, arrow) = split_block(&bytes);
        assert_eq!(arrow, expected.ipc());
        // The numbers of rows 4 to 10, counting from 1.
        assert_eq!(
            header["numbers"],
            serde_json::json!(["4", "5", "6", "7", "8", "9", "10"])
        );
        assert_report(&header["report"], "7 rows", "2 columns", arrow.len());
        assert_eq!(header.as_object().expect("an object").len(), 2);
    }

    #[test]
    fn block_command_answers_a_stored_block_with_its_row_numbers_and_arrow_bytes() {
        let sample = SampleDirectory::empty("stored-block");
        let table =
            open_stored(&SampleGate::default(), &sample.path, SMALL).expect("the result opens");
        let columns = ["document_id".to_owned(), "measure_002".to_owned()];
        let expected = native_block(&table, 50, 12, &columns);

        let response = tauri::test::get_ipc_response(
            &webview(Some(table)),
            block_request(serde_json::json!({
                "offset": 50,
                "length": 12,
                "columns": columns,
            })),
        );

        let bytes = block_of(response);
        let (header, arrow) = split_block(&bytes);
        assert_eq!(arrow, expected.ipc());
        let numbers: Vec<String> = (51..=62).map(|number| number.to_string()).collect();
        assert_eq!(header["numbers"], serde_json::json!(numbers));
        assert_report(&header["report"], "12 rows", "2 columns", arrow.len());
    }

    #[test]
    fn block_past_the_end_is_numbered_only_as_far_as_it_has_rows() {
        let sample = SampleDirectory::empty("numbers-end");
        let table =
            open_stored(&SampleGate::default(), &sample.path, SMALL).expect("the result opens");
        let rows = rows_and_columns(&table).0;
        let columns = ["document_id".to_owned()];
        let webview = webview(Some(table));

        let last = block_of(tauri::test::get_ipc_response(
            &webview,
            block_request(serde_json::json!({
                "offset": rows - 2,
                "length": 10,
                "columns": columns,
            })),
        ));
        let beyond = block_of(tauri::test::get_ipc_response(
            &webview,
            block_request(serde_json::json!({
                "offset": rows + 5,
                "length": 10,
                "columns": columns,
            })),
        ));

        assert_eq!(
            split_block(&last).0["numbers"],
            serde_json::json!([(rows - 1).to_string(), rows.to_string()])
        );
        assert_report(
            &split_block(&last).0["report"],
            "2 rows",
            "1 column",
            split_block(&last).1.len(),
        );
        assert_eq!(split_block(&beyond).0["numbers"], serde_json::json!([]));
        assert_report(
            &split_block(&beyond).0["report"],
            "0 rows",
            "1 column",
            split_block(&beyond).1.len(),
        );
    }

    #[test]
    fn an_opened_table_reports_its_figures_as_text() {
        let sample = SampleDirectory::empty("figures");
        let sample = Sample::new(sample.path.clone(), SMALL);
        let gate = SampleGate::default();

        let window = sample_window_view(
            crate::test_support::fixture_engine().as_ref(),
            &gate,
            &OpenTable::default(),
            &sample,
            10,
        )
        .expect("the window opens");
        let stored = sample_result_view(
            crate::test_support::fixture_engine().as_ref(),
            &gate,
            &OpenTable::default(),
            &sample,
        )
        .expect("the result opens");

        for view in [window, stored] {
            let view = serde_json::to_value(view).expect("the view serializes");
            let rows = view["rows"].as_u64().expect("a row count");
            // Below a thousand rows a count has no separator.
            assert!(rows < 1000);
            let figures = &view["figures"];
            assert_eq!(figures["rows"], format!("{rows} rows"));
            assert_eq!(figures["columns"], format!("{SMALL_COLUMNS} columns"));
            let opened = figures["opened"].as_str().expect("the open time is text");
            assert!(
                ["µs", "ms", " s"].iter().any(|unit| opened.ends_with(unit)),
                "{opened:?} is not a time"
            );
            assert_eq!(figures.as_object().expect("an object").len(), 3);
        }
    }

    #[test]
    fn columns_say_which_of_them_hold_numbers() {
        let sample = SampleDirectory::empty("numeric");
        let table =
            open_window(&SampleGate::default(), &sample.path, SMALL, 5).expect("the window opens");

        let (_, columns) = rows_and_columns(&table);

        let numeric: Vec<(&str, bool)> = columns
            .iter()
            .map(|column| {
                (
                    column["dataType"].as_str().expect("a dtype"),
                    column["numeric"].as_bool().expect("a flag"),
                )
            })
            .collect();
        assert!(numeric.contains(&("i32", true)), "{numeric:?}");
        assert!(numeric.contains(&("f64", true)), "{numeric:?}");
        assert!(numeric.contains(&("str", false)), "{numeric:?}");
        assert!(numeric.contains(&("date", false)), "{numeric:?}");
        assert!(
            numeric
                .iter()
                .all(|(dtype, flag)| *flag == (*dtype == "i32" || *dtype == "f64")),
            "{numeric:?}"
        );
    }

    /// The bytes as lowercase hexadecimal text.
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// A block as the view's fixture holds it: what was asked for and the frame
    /// answered, with the time the engine took fixed so that the frame is the same
    /// on every run.
    fn block_snapshot(
        table: &Opened,
        offset: usize,
        length: usize,
        columns: &[&str],
    ) -> serde_json::Value {
        let columns: Vec<String> = columns.iter().map(|name| (*name).to_owned()).collect();
        let block = native_block(table, offset, length, &columns);
        let frame = frame(offset, &block, Duration::from_micros(850)).expect("the block is framed");
        serde_json::json!({
            "request": { "offset": offset, "length": length, "columns": columns },
            "frame": hex(&frame),
        })
    }

    #[test]
    fn the_snapshots_are_what_the_commands_return() {
        let sample = SampleDirectory::empty("snapshots");
        let gate = SampleGate::default();
        let window = open_window(&gate, &sample.path, SMALL, 10).expect("the window opens");
        let stored = open_stored(&gate, &sample.path, SMALL).expect("the result opens");
        let opened = Duration::from_millis(12);
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let table_view = |table: &Opened| {
            let view = table
                .view(
                    crate::test_support::fixture_engine().as_ref(),
                    &request,
                    opened,
                )
                .expect("the engine gives the table metadata");
            serde_json::to_value(view).expect("the view serializes")
        };
        let columns = [
            "document_id",
            "timestamp",
            "date_of_receipt",
            "measure_001",
            "measure_003",
        ];
        let snapshots = [
            ("table-window.json", table_view(&window)),
            ("table-result.json", table_view(&stored)),
            (
                "table-block-window.json",
                block_snapshot(&window, 3, 7, &columns),
            ),
            (
                "table-block-result.json",
                block_snapshot(&stored, 78, 10, &columns),
            ),
        ];
        for (file, returned) in &snapshots {
            crate::snapshot::check(file, returned, REFRESH, REFRESH_COMMAND);
        }
    }

    /// The kind that follows `kind` in the list the view's contract gives, or `None` after the
    /// last. A list cannot be checked against the enum it lists, which Rust does not let a
    /// program enumerate, so this names every variant: adding one does not compile until it has
    /// a place here, and the test below walks the chain and expects it to be `ErrorKind::ALL`.
    /// The walk reaches only the kinds linked from the first, so add a new kind inside or at the
    /// end of the chain.
    const fn next_kind(kind: ErrorKind) -> Option<ErrorKind> {
        match kind {
            ErrorKind::NoSuchStep => Some(ErrorKind::NotRun),
            ErrorKind::NotRun => Some(ErrorKind::Refused),
            ErrorKind::Refused => Some(ErrorKind::Limit),
            ErrorKind::Limit => Some(ErrorKind::Stale),
            ErrorKind::Stale => Some(ErrorKind::UnknownName),
            ErrorKind::UnknownName => Some(ErrorKind::Failed),
            ErrorKind::Failed => Some(ErrorKind::EngineStopped),
            ErrorKind::EngineStopped => Some(ErrorKind::EngineOutOfMemory),
            ErrorKind::EngineOutOfMemory => Some(ErrorKind::EnginePanicked),
            ErrorKind::EnginePanicked => Some(ErrorKind::EngineUnavailable),
            ErrorKind::EngineUnavailable => None,
        }
    }

    #[test]
    fn an_ended_engine_and_an_engine_that_cannot_start_have_their_own_error_kinds() {
        use dageist_engine_client::WorkerFailure;
        use dageist_engine_contract::polars::QueryError;
        use dageist_engine_contract::{EngineError, StaleHandle};

        for error in [
            EngineError::from(WorkerFailure::Exited {
                status: None,
                stderr: Vec::new(),
            }),
            EngineError::from(WorkerFailure::GenerationRetired),
            EngineError::from(WorkerFailure::ReleaseDeadline),
            EngineError::stale_handle("engine handle", StaleHandle::Frame),
        ] {
            let view = ErrorView::from(&error);
            assert_eq!(view.kind, ErrorKind::EngineStopped);
            assert_eq!(view.message, error.to_string());
            assert_eq!(
                ErrorView::from(QueryError::Rejected(error)).kind,
                ErrorKind::Failed
            );
        }

        let ran_out =
            EngineError::out_of_memory("engine subprocess", WorkerFailure::GenerationRetired);
        let view = ErrorView::from(&ran_out);
        assert_eq!(view.kind, ErrorKind::EngineOutOfMemory);
        assert_eq!(view.message, ran_out.to_string());
        assert_eq!(
            serde_json::to_value(&view).unwrap()["kind"],
            "engineOutOfMemory"
        );

        for error in [
            EngineError::from(WorkerFailure::Compatibility),
            EngineError::from(WorkerFailure::QuestionsUnavailable),
            EngineError::unavailable("engine subprocess", WorkerFailure::TablesUnavailable),
        ] {
            let view = ErrorView::from(&error);
            assert_eq!(view.kind, ErrorKind::EngineUnavailable);
            assert_eq!(view.message, error.to_string());
        }

        for error in [
            EngineError::cancelled("engine request"),
            EngineError::deadline_exceeded("engine request"),
            EngineError::request("engine handle", "no such table"),
            EngineError::from(WorkerFailure::Unexpected("a reply")),
        ] {
            let view = ErrorView::from(&error);
            assert_eq!(view.kind, ErrorKind::Failed);
            assert_eq!(view.message, error.to_string());
        }
    }

    #[test]
    fn a_panic_of_polars_has_its_own_error_kind_and_carries_what_polars_said() {
        use dageist_editor::document::RunError;
        use dageist_engine_contract::{EngineError, PolarsPanic};

        let panicked = || {
            EngineError::panicked(PolarsPanic::new(
                "cannot get ref Float64 from Boolean",
                Some("vendor/polars/crates/polars-core/src/series/mod.rs:10:5"),
            ))
        };
        let view = ErrorView::from(&panicked());
        assert_eq!(
            serde_json::to_value(&view).unwrap()["kind"],
            "enginePanicked"
        );
        assert!(view.message.contains("Polars panicked"), "{}", view.message);
        assert!(
            view.message.contains("cannot get ref Float64 from Boolean"),
            "{}",
            view.message
        );
        let run = ErrorView::from(RunError::Engine(panicked()));
        assert_eq!(
            serde_json::to_value(&run).unwrap()["kind"],
            "enginePanicked"
        );
    }

    #[test]
    fn a_refusal_past_an_engine_limit_has_the_limit_kind_however_it_arrives() {
        use dageist_engine_contract::limits;
        use dageist_engine_contract::polars::QueryError;

        let refusal = limits::check_block_rows(limits::MAX_BLOCK_ROWS + 1).unwrap_err();
        let message = "a block holds at most 10000 rows";
        for view in [
            ErrorView::from(&refusal),
            ErrorView::from(refusal),
            ErrorView::from(QueryError::Rejected(
                limits::check_block_rows(limits::MAX_BLOCK_ROWS + 1).unwrap_err(),
            )),
        ] {
            assert_eq!(view, ErrorView::of(ErrorKind::Limit, message));
        }
    }

    #[test]
    fn the_list_of_error_kinds_is_every_kind_in_order() {
        let mut walked = vec![ErrorKind::NoSuchStep];
        while let Some(following) = next_kind(walked[walked.len() - 1]) {
            // More than the list has, so a chain that loops fails and does not hang.
            assert!(walked.len() < 64, "the chain does not end");
            walked.push(following);
        }
        assert_eq!(walked, ErrorKind::ALL);
    }

    #[test]
    fn block_command_without_an_open_table_reports_it() {
        let response = tauri::test::get_ipc_response(
            &webview(None),
            block_request(serde_json::json!({ "offset": 0, "length": 5, "columns": [] })),
        );

        match response {
            Err(error) => assert_eq!(
                error,
                serde_json::json!({ "kind": "failed", "message": "no table is open" })
            ),
            Ok(body) => panic!("expected an error, got {body:?}"),
        }
    }

    #[test]
    fn block_command_with_an_unknown_column_reports_it() {
        let sample = SampleDirectory::empty("unknown");
        let table =
            open_window(&SampleGate::default(), &sample.path, SMALL, 5).expect("the window opens");

        let response = tauri::test::get_ipc_response(
            &webview(Some(table)),
            block_request(serde_json::json!({
                "offset": 0,
                "length": 5,
                "columns": ["no_such_column"],
            })),
        );

        let error = response.expect_err("an unknown column is refused");
        assert_eq!(error["kind"], "failed");
        let message = error["message"].as_str().expect("a message");
        assert!(
            message.starts_with("selecting block columns"),
            "unexpected message: {message}"
        );
    }

    #[test]
    fn window_command_refuses_more_keys_than_a_window_may_hold() {
        let app = mock_builder()
            .manage(SampleGate::default())
            .manage(OpenTable::default())
            .manage(workspace())
            .invoke_handler(tauri::generate_handler![super::open_sample_window])
            .build(mock_context(noop_assets()))
            .expect("the mock application builds");
        let window = WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
            .build()
            .expect("the mock window builds");
        let mut request = block_request(serde_json::json!({ "keys": 50_001 }));
        request.cmd = "open_sample_window".into();

        // The limit is checked before any sample is looked for or generated.
        let response = tauri::test::get_ipc_response(&window, request);

        match response {
            Err(error) => assert_eq!(
                error,
                serde_json::json!({
                    "kind": "limit",
                    "message": "a working window holds at most 50000 keys"
                })
            ),
            Ok(body) => panic!("expected an error, got {body:?}"),
        }
    }

    #[test]
    fn block_command_refuses_more_rows_than_a_block_may_hold() {
        let sample = SampleDirectory::empty("too-long");
        let table =
            open_window(&SampleGate::default(), &sample.path, SMALL, 5).expect("the window opens");

        let response = tauri::test::get_ipc_response(
            &webview(Some(table)),
            block_request(serde_json::json!({ "offset": 0, "length": 10_001, "columns": [] })),
        );

        match response {
            Err(error) => assert_eq!(
                error,
                serde_json::json!({
                    "kind": "limit",
                    "message": "a block holds at most 10000 rows"
                })
            ),
            Ok(body) => panic!("expected an error, got {body:?}"),
        }
    }

    #[test]
    fn commands_arriving_together_open_the_same_complete_sample() {
        let sample = SampleDirectory::empty("together");
        let gate = SampleGate::default();
        let start = std::sync::Barrier::new(4);

        let rows: Vec<u64> = std::thread::scope(|scope| {
            let openers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        let table =
                            open_stored(&gate, &sample.path, SMALL).expect("the result opens");
                        rows_and_columns(&table).0
                    })
                })
                .collect();
            openers
                .into_iter()
                .map(|opener| opener.join().expect("an opener finishes"))
                .collect()
        });

        // Read afterwards, alone, the sample holds what every opener saw.
        let settled = open_stored(&gate, &sample.path, SMALL).expect("the result reopens");
        let expected = rows_and_columns(&settled).0;
        assert!(
            (80..=320).contains(&expected),
            "{expected} rows for forty keys"
        );
        assert_eq!(rows, [expected; 4]);
        let lock = sample.root.join("published.lock");
        assert!(lock.is_file(), "the sample generation lock remains");
        let left_over = fs::read_dir(&sample.root)
            .expect("the fixture root is listed")
            .map(|entry| entry.expect("the fixture entry is readable").path())
            .any(|path| path != sample.path && path != lock);
        assert!(
            !left_over,
            "no partly written sample is left beside the sample"
        );
    }
}
