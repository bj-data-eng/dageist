//! Commands that report a transform of the graph: what is connected to it, the document it holds
//! with what running it reports, the edits of that document, and the rows after one of its steps.
//!
//! Each command names the transform by its id. Its document and revision are the core's
//! session's, held in the host's [`Workspace`]; what its steps run on is what working the graph
//! out binds to its inputs, and its working rows are the first rows of the table its steps start
//! from. The commands are thin: the functions beside them answer, so that a host other than
//! Tauri can serve the same views. The shapes mirror `NodeView`, `DocumentStateView`,
//! `EditAnswerView` and `RowsView` in `ui/packages/host/src/contract.ts`.

use dageist::{Bindings, Request, Session, WORKING_ROWS, WorkedCacheStage, Workings};
use dageist_editor::document::{Document, RowsError};
#[cfg(test)]
use dageist_engine_contract::Engine;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{EngineContext, GraphEngine};
use dageist_engine_contract::{EngineError, Frame, WorkingRows};
use dageist_engine_contract::{InputKind, Inputs, Origin, StepId};
use dageist_graph::NodeId;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use crate::budget::Work;
use crate::document::{
    DocumentStateView, EditAnswerView, EditRequest, document_error, document_state_view, edit_view,
};
use crate::failure::{ErrorKind, ErrorView};
use crate::graph::known_id;
use crate::graph::workspace::{WorkedSnapshot, Workspace};
use crate::report::{NamedDtypeView, RunView, ValuesView};

/// The most rows a preview may hold. A preview is what a step list shows
/// beside its steps, so it stays a window.
const MAX_PREVIEW_ROWS: usize = 1_000;

/// What supplies an input to the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OriginView {
    /// The table a node gives, by the node's name.
    Node { name: String },
    /// One column of the table a node gives.
    Column { node: String, column: String },
    /// A value set on the graph itself, which no node gives.
    Parameter,
}

fn origin_view(origin: &Origin) -> OriginView {
    match origin {
        Origin::Node(name) => OriginView::Node { name: name.clone() },
        Origin::Column { node, column } => OriginView::Column {
            node: node.clone(),
            column: column.clone(),
        },
        Origin::Parameter => OriginView::Parameter,
    }
}

/// The table the steps start from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceView {
    name: String,
    from: OriginView,
    columns: Vec<NamedDtypeView>,
}

/// One input of the node: a table, a value or a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum InputView {
    /// A connected table, with its columns.
    Table {
        name: String,
        from: OriginView,
        columns: Vec<NamedDtypeView>,
    },
    /// A connected value, as Polars writes it, or `null` where it is
    /// null.
    Value {
        name: String,
        from: OriginView,
        dtype: String,
        value: Option<String>,
    },
    /// A connected list of values of one dtype, with its first values.
    List {
        name: String,
        from: OriginView,
        dtype: String,
        values: ValuesView,
    },
}

/// What the node is connected to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeView {
    /// The table the steps start from, and `None` where the query gives its table at its start,
    /// which no node gives.
    source: Option<SourceView>,
    /// Every other input, in the order of their names.
    inputs: Vec<InputView>,
}

/// The rows after a step, every cell as a string and a null as `null`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowsView {
    columns: Vec<NamedDtypeView>,
    rows: Vec<Vec<Option<String>>>,
}

fn failed(what: &str, error: impl std::fmt::Display) -> ErrorView {
    ErrorView::new(format!("{what}: {error}"))
}

/// What the transform `node`'s steps run on, as working the graph out binds it.
///
/// # Errors
///
/// When the graph has no such transform, or its steps cannot run.
#[cfg(test)]
pub(crate) fn bindings_of(
    session: &Session,
    node: &NodeId,
    engine: &dyn Engine,
) -> Result<Bindings, ErrorView> {
    let (bindings, ()) = from_workings(session, node, || {
        session
            .work_out_cached(
                dageist_engine_contract::EngineContext::new(
                    engine,
                    &dageist_engine_contract::RequestContext::within(
                        std::time::Duration::from_secs(60),
                    ),
                ),
                &dageist::WorkedCache::default(),
            )
            .map(|(workings, _)| workings)
            .map(|workings| (workings, ()))
    })?;
    Ok(bindings)
}

pub(crate) fn bindings_cached(
    snapshot: &WorkedSnapshot,
    node: &NodeId,
    engine: EngineContext<'_, dyn GraphEngine>,
) -> Result<(Bindings, WorkedCacheStage), ErrorView> {
    from_workings(&snapshot.session, node, || {
        snapshot.session.work_out_cached(engine, &snapshot.cache)
    })
}

fn from_workings<T>(
    session: &Session,
    node: &NodeId,
    work_out: impl FnOnce() -> Result<(Workings, T), EngineError>,
) -> Result<(Bindings, T), ErrorView> {
    if session.document(node).is_none() {
        return Err(document_error(dageist::DocumentError::NoSuchTransform(
            node.clone(),
        )));
    }
    let (mut workings, stage) = work_out()?;
    let worked = workings.take(node).unwrap_or_default();
    let bindings = worked.bindings.ok_or_else(|| {
        // A refused writer stops no step, so it is no reason here.
        let why = worked
            .problems
            .iter()
            .filter(|problem| !matches!(problem, dageist::Problem::WriterRefused(_)))
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        ErrorView::new(format!("the steps cannot run: {why}"))
    })?;
    Ok((bindings, stage))
}

/// What the transform `node` is connected to: the table its steps start from, where that is a
/// connected table, and every other input with what supplies it and its columns, its value or its
/// first values.
///
/// # Errors
///
/// When the graph has no such transform, or its steps cannot run.
pub fn node_view(workspace: &Workspace, node: &str) -> Result<NodeView, ErrorView> {
    let node = known_id(node)?;
    let editor_request = Work::Graph.request();
    let engine = workspace.engine_context(&editor_request);
    let snapshot = workspace.worked_snapshot();
    let (bindings, stage) = bindings_cached(&snapshot, &node, engine)?;
    let source = bindings
        .table_name
        .as_ref()
        .map(|table_name| -> Result<SourceView, ErrorView> {
            let columns = engine.engine.columns(engine.request, &bindings.table)?;
            Ok(SourceView {
                // The table the steps start from is called as an input would be.
                name: dageist_graph::InputName::made_from(table_name).to_string(),
                from: origin_view(&Origin::Node(table_name.clone())),
                columns: NamedDtypeView::of_columns(&columns),
            })
        })
        .transpose()?;
    let view = NodeView {
        source,
        inputs: inputs_view(&bindings.inputs, engine)?,
    };
    snapshot.publish(workspace, stage);
    Ok(view)
}

/// What `inputs` hold, each with what supplies it and its columns, its value or its first values.
pub(crate) fn inputs_view(
    inputs: &Inputs,
    engine: EngineContext<'_, dyn GraphEngine>,
) -> Result<Vec<InputView>, ErrorView> {
    Ok(engine
        .engine
        .describe_inputs(engine.request, inputs)
        .map_err(|error| match error {
            QueryError::Rejected(error) => failed("describing the inputs", error),
            QueryError::Engine(error) => error.into(),
        })?
        .into_iter()
        .map(|input| {
            let name = input.name().to_owned();
            let from = origin_view(input.origin());
            match input.kind() {
                InputKind::Table(columns) => InputView::Table {
                    name,
                    from,
                    columns: NamedDtypeView::of_columns(columns),
                },
                InputKind::Value { dtype, value } => InputView::Value {
                    name,
                    from,
                    dtype: dtype.clone(),
                    value: value.clone(),
                },
                InputKind::List { dtype, values } => InputView::List {
                    name,
                    from,
                    dtype: dtype.clone(),
                    values: ValuesView::of(values),
                },
            }
        })
        .collect())
}

/// Runs `document` on its working rows with `bindings`, and reports each step.
///
/// # Errors
///
/// When the working rows cannot be read or Polars cannot run the document.
pub fn run_view(
    document: &Document,
    bindings: &Bindings,
    engine: EngineContext<'_, dyn GraphEngine>,
) -> Result<RunView, ErrorView> {
    let working = working_rows(&bindings.table, engine)?;
    let report = document
        .run_on(&bindings.inputs, &working, engine)
        .map_err(ErrorView::from)?;
    Ok(RunView::of_report(&report, document))
}

/// The rows after the step `step` of the document of the transform `node` at `revision`, at
/// most `limit` of them.
///
/// A failure says which kind it is: a `limit` over what a preview holds, a document at another
/// revision that is `stale`, a step the document does not have, a step that was `refused`, a step
/// that was `notRun` because one before it was refused, or otherwise `failed`.
pub fn rows_view(
    workspace: &Workspace,
    node: &str,
    revision: u64,
    step: &str,
    limit: usize,
) -> Result<RowsView, ErrorView> {
    let editor_request = Work::Graph.request();
    let engine = workspace.engine_context(&editor_request);
    if limit > MAX_PREVIEW_ROWS {
        return Err(ErrorView::of(
            ErrorKind::Limit,
            format!("a preview holds at most {MAX_PREVIEW_ROWS} rows"),
        ));
    }
    let node = known_id(node)?;
    let snapshot = workspace.worked_snapshot();
    let (document, current) = snapshot
        .session
        .document(&node)
        .ok_or_else(|| document_error(dageist::DocumentError::NoSuchTransform(node.clone())))?;
    if current != revision {
        return Err(document_error(dageist::DocumentError::Stale(
            dageist::Stale {
                asked: revision,
                current,
            },
        )));
    }
    let request = Request::new(&snapshot.session, snapshot.generation, &node);
    if let Ok(step) = StepId::new(step)
        && document
            .steps()
            .iter()
            .any(|candidate| candidate.id() == &step)
        && let Some(input) = request.ready(workspace.preparations(), false)
    {
        let preview = input.preview(document, &Inputs::new(), &step, limit, engine);
        if !matches!(&preview, Err(RowsError::Engine(error)) if error.is_worth_asking_again()) {
            return preview_view(preview, &step);
        }
        engine.request.check()?;
        request.invalidate_ready(workspace.preparations(), &input);
        let (bindings, stage) = bindings_cached(&snapshot, &node, engine)?;
        let view = preview_view(
            document.preview(
                &bindings.inputs,
                &working_rows(&bindings.table, engine)?,
                &step,
                limit,
                engine,
            ),
            &step,
        )?;
        snapshot.publish(workspace, stage);
        return Ok(view);
    }
    let (bindings, stage) = bindings_cached(&snapshot, &node, engine)?;
    let view = rows_of(document, &bindings, step, limit, engine)?;
    snapshot.publish(workspace, stage);
    Ok(view)
}

/// The rows after the step `step` of `document` run with `bindings`, at most `limit` of them.
fn working_rows(
    table: &Frame,
    engine: EngineContext<'_, dyn GraphEngine>,
) -> Result<WorkingRows, ErrorView> {
    engine
        .engine
        .working_rows(engine.request, table, WORKING_ROWS, &|| false)?
        .ok_or_else(|| ErrorView::new("the working rows request stopped"))
}

fn rows_of(
    document: &Document,
    bindings: &Bindings,
    step: &str,
    limit: usize,
    engine: EngineContext<'_, dyn GraphEngine>,
) -> Result<RowsView, ErrorView> {
    let step = StepId::new(step).map_err(|error| {
        ErrorView::of(ErrorKind::NoSuchStep, format!("naming the step: {error}"))
    })?;
    let working = working_rows(&bindings.table, engine)?;
    preview_view(
        document.preview(&bindings.inputs, &working, &step, limit, engine),
        &step,
    )
}

fn preview_view(
    result: Result<dageist_engine_contract::Preview, RowsError>,
    step: &StepId,
) -> Result<RowsView, ErrorView> {
    let preview = result.map_err(|error| {
        let kind = match &error {
            RowsError::NoSuchStep(_) => ErrorKind::NoSuchStep,
            RowsError::Refused(refusal) if refusal.location().step_id() == Some(step) => {
                ErrorKind::Refused
            }
            RowsError::Refused(_) => ErrorKind::NotRun,
            RowsError::Incomplete(location) if location.step_id() == Some(step) => {
                ErrorKind::Refused
            }
            RowsError::Incomplete(_) => ErrorKind::NotRun,
            RowsError::Collecting(_) => ErrorKind::Failed,
            RowsError::Engine(error) => return error.into(),
        };
        ErrorView::of(kind, format!("previewing the rows: {error}"))
    })?;
    Ok(RowsView {
        columns: NamedDtypeView::of_columns(preview.columns()),
        rows: preview.rows().to_vec(),
    })
}

/// Reports what the transform `node` is connected to.
#[tauri::command]
pub async fn node_inputs<R: Runtime>(
    app: AppHandle<R>,
    node: String,
) -> Result<NodeView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        node_view(&workspace, &node)
    })
    .await
}

/// Reports the document of the transform `node`, the revision it is at, and what running it
/// reported.
#[tauri::command]
pub async fn node_document<R: Runtime>(
    app: AppHandle<R>,
    node: String,
) -> Result<DocumentStateView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        document_state_view(&workspace, &node)
    })
    .await
}

/// Makes the edits `edits` in order on the document of the transform `node`, which must be at
/// `revision`, and reports the edited document with its new revision and what running it
/// reported, or which edit the engine refused and why. The edits are made whole or not at all.
#[tauri::command]
pub async fn edit_document<R: Runtime>(
    app: AppHandle<R>,
    node: String,
    revision: u64,
    edits: Vec<EditRequest>,
) -> Result<EditAnswerView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        edit_view(&workspace, &node, revision, &edits)
    })
    .await
}

/// Gives the rows after the step `step` of the document of the transform `node` at `revision`,
/// at most `limit` of them, which is at most `MAX_PREVIEW_ROWS`.
#[tauri::command]
pub async fn rows_after_step<R: Runtime>(
    app: AppHandle<R>,
    node: String,
    revision: u64,
    step: String,
    limit: usize,
) -> Result<RowsView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        rows_view(&workspace, &node, revision, &step, limit)
    })
    .await
}

#[cfg(test)]
pub(crate) mod tests;
