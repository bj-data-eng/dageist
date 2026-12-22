//! Commands that open the sample table and serve blocks of it to the view.
//!
//! The engine owns the table. The view can look at it two ways: as a working
//! window of whole keys held in memory, or as the stored result, read from
//! its Parquet files one block at a time. These commands hold whichever is
//! open between calls, report its shape as a serializable view and answer
//! blocks as the raw bytes of a frame: the number of each row and a report of
//! the block, written as strings here, and then the block's Arrow IPC stream, which
//! the view reads. [`crate::block`] describes the frame.
//!
//! The commands are thin: the functions beside them answer, so that a host
//! other than Tauri can serve the same views.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use dageist_engine_contract::ColumnInfo;
use dageist_engine_contract::sample::{DOCUMENT_COLUMNS, documents_generated};
use dageist_engine_contract::{Engine, SampleSpec};
use dageist_engine_contract::{RequestContext, limits};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, Runtime};

pub(crate) mod open_table;

use crate::block::frame;
use crate::budget::Work;
use crate::failure::ErrorView;
use crate::figures::{elapsed, quantity};
use crate::graph::workspace::Workspace;
use open_table::{OpenTable, Opened};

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

/// One column of the open table, as presented to the view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnView {
    name: String,
    dtype: String,
    numeric: bool,
}

/// The figures of the open table, written as strings for the view to show as they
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
                    dtype: column.dtype.clone(),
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

/// Lets one command at a time check for the sample and generate it, so two
/// commands arriving together never write it at once or read it half written.
///
/// The engine serializes the writes of generators of one folder with a lock file beside it.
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
fn open_working_window(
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
        .map(|table| Opened::WorkingWindow {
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

    /// The sample the application serves, sharing the bridge's default cache.
    fn of_app<R: Runtime>(app: &AppHandle<R>) -> Result<Self, ErrorView> {
        #[cfg(windows)]
        {
            use tauri::utils::config::AppDirectoriesOverride;

            let config = app.config();
            let explicit_cache = match &config.app.app_directories_override {
                Some(AppDirectoriesOverride::Root(_)) => true,
                Some(AppDirectoriesOverride::Directories(directories)) => {
                    directories.cache.is_some()
                }
                None => false,
            };
            // Tauri's Windows default uses the Shell's known folder. The bridge also honors
            // an inherited LOCALAPPDATA, so use the same lookup when no cache was configured.
            if !explicit_cache
                && let Some(cache) = crate::folders::application_cache(&config.identifier)
            {
                return Ok(Self::in_cache(&cache));
            }
        }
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
/// keeps it open in `open` and reports its shape. A working window holds at most
/// [`limits::MAX_WORKING_WINDOW_KEYS`].
///
/// The first call generates the sample.
pub fn sample_working_window_view(
    engine: &dyn Engine,
    gate: &SampleGate,
    open: &OpenTable,
    sample: &Sample,
    keys: u32,
) -> Result<TableView, ErrorView> {
    let started = Instant::now();
    limits::check_working_window_keys(keys)?;
    let request = Work::OpenTable.request();
    let table = open_working_window(engine, &request, gate, &sample.directory, sample.spec, keys)?;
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

#[cfg(all(test, any(unix, windows)))]
thread_local! {
    static BEFORE_BLOCK_PUBLICATION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(all(test, any(unix, windows)))]
pub(crate) fn before_next_block_publication(action: impl FnOnce() + 'static) {
    BEFORE_BLOCK_PUBLICATION.with(|slot| {
        assert!(slot.replace(Some(Box::new(action))).is_none());
    });
}

/// Returns `length` rows of the table open in `open` starting at `offset`,
/// limited to `columns`, as the bytes of a frame: the number of each row and a
/// report of the block, and the block as an Arrow IPC stream of strings. A block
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
    #[cfg(all(test, any(unix, windows)))]
    if let Some(action) = BEFORE_BLOCK_PUBLICATION.with(std::cell::RefCell::take) {
        action();
    }
    open.check_selection(&selection, Some(&table))?;
    Ok(bytes)
}

/// Opens a working window of `keys` whole keys of the sample table, held in
/// memory, and reports its shape. A working window holds at most
/// [`limits::MAX_WORKING_WINDOW_KEYS`].
///
/// The first call generates the sample into the application cache.
#[tauri::command]
pub async fn open_sample_working_window<R: Runtime>(
    app: AppHandle<R>,
    keys: u32,
) -> Result<TableView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        let gate = app.state::<SampleGate>();
        let open = app.state::<OpenTable>();
        sample_working_window_view(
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
/// the block, and the block as an Arrow IPC stream of strings. A block holds at most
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
