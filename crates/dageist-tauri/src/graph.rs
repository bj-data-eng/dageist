//! Commands that report and edit the graph the host holds: the graph view the
//! canvas draws, the edits of the graph and its layout, and the system's file
//! dialog that picks a source's or an output's file.
//!
//! The host holds one [`Workspace`]: the core's session, which holds the graph,
//! its layout and each transform's step document, and the workspace on disk every
//! edit is saved to as a commit. Commands work out graphs on snapshots, then publish
//! and save edits under the session lock to keep the commits in order. The commands
//! are thin: the functions beside them answer, so that the bridge serves the same
//! views. The shapes mirror `GraphView`,
//! `GraphEditRequest`, `GraphEditAnswerView` and `BoundsView` in
//! `ui/packages/host/src/contract.ts`.

use std::path::Path;

use dageist::{Problem, Session, Workings};
use dageist::{WorkedCache, WorkedCacheStage};
use dageist_engine_contract::EngineError;
use dageist_graph::{
    Body, CanvasPosition, Edit, Feed, File, Format, InputKind, InputName, Kind, Name, NodeBounds,
    NodeId, Parameter, ParameterName, Reference, Size, Slot,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

pub(crate) mod workspace;

use crate::budget::Work;
use crate::failure::{ErrorKind, ErrorView};
use crate::report::NamedDtypeView;
use workspace::{WorkedSnapshot, WorkedView, Workspace};

// -- Views ---------------------------------------------------------------------------------

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NodeKindView {
    /// Reads a table from a file.
    Source,
    /// Runs steps on a table.
    Transform,
    /// Writes a table to a file.
    Output,
    /// Holds named values.
    Parameters,
}

impl NodeKindView {
    const fn of(kind: Kind) -> Self {
        match kind {
            Kind::Source => Self::Source,
            Kind::Transform => Self::Transform,
            Kind::Output => Self::Output,
            Kind::Parameters => Self::Parameters,
        }
    }

    const fn kind(self) -> Kind {
        match self {
            Self::Source => Kind::Source,
            Self::Transform => Kind::Transform,
            Self::Output => Kind::Output,
            Self::Parameters => Kind::Parameters,
        }
    }
}

/// What an input takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TakesView {
    /// A whole table.
    Table,
    /// One value.
    Value,
    /// The values of one column.
    List,
}

impl TakesView {
    const fn of(kind: InputKind) -> Self {
        match kind {
            InputKind::Table => Self::Table,
            InputKind::Value => Self::Value,
            InputKind::List => Self::List,
        }
    }

    const fn kind(self) -> InputKind {
        match self {
            Self::Table => InputKind::Table,
            Self::Value => InputKind::Value,
            Self::List => InputKind::List,
        }
    }
}

/// A position on a node a reference fills.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum SlotView {
    /// The table a transform's steps start from.
    Table,
    /// A named input of a transform.
    Input { name: String },
    /// The table an output writes.
    Written,
}

impl SlotView {
    fn of(slot: &Slot) -> Self {
        match slot {
            Slot::Table => Self::Table,
            Slot::Input(name) => Self::Input {
                name: name.as_str().to_owned(),
            },
            Slot::Written => Self::Written,
        }
    }

    fn slot(&self) -> Result<Slot, ErrorView> {
        Ok(match self {
            Self::Table => Slot::Table,
            Self::Input { name } => Slot::Input(input_name(name)?),
            Self::Written => Slot::Written,
        })
    }
}

/// What a node reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ReferenceView {
    /// The table a node gives.
    Table { node: String },
    /// The values of one column of the table a node gives.
    Column { node: String, column: String },
    /// One value of a Parameters node.
    Parameter { node: String, name: String },
}

impl ReferenceView {
    fn of(reference: &Reference) -> Self {
        match reference {
            Reference::Table { node } => Self::Table {
                node: node.to_string(),
            },
            Reference::Column { node, column } => Self::Column {
                node: node.to_string(),
                column: column.clone(),
            },
            Reference::Parameter { node, name } => Self::Parameter {
                node: node.to_string(),
                name: name.to_string(),
            },
        }
    }

    fn reference(&self) -> Result<Reference, ErrorView> {
        Ok(match self {
            Self::Table { node } => Reference::Table {
                node: known_id(node)?,
            },
            Self::Column { node, column } => Reference::Column {
                node: known_id(node)?,
                column: column.clone(),
            },
            Self::Parameter { node, name } => Reference::Parameter {
                node: known_id(node)?,
                name: ParameterName::new(name.as_str()).map_err(unknown)?,
            },
        })
    }
}

/// An output a slot can be filled from: a node's table, whole or by a column, or one value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FeedView {
    /// The table a node gives.
    Table { node: String },
    /// One value of a Parameters node.
    Parameter { node: String, name: String },
}

impl FeedView {
    fn of(fit: &Feed) -> Self {
        match fit {
            Feed::Table(node) => Self::Table {
                node: node.to_string(),
            },
            Feed::Parameter(reference) => match ReferenceView::of(reference) {
                ReferenceView::Parameter { node, name } => Self::Parameter { node, name },
                ReferenceView::Table { node } | ReferenceView::Column { node, .. } => {
                    Self::Table { node }
                }
            },
        }
    }
}

/// One slot of a node: what it takes, what fills it, and what could.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SlotStateView {
    slot: SlotView,
    takes: TakesView,
    from: Option<ReferenceView>,
    feeds: Vec<FeedView>,
}

/// A file a source reads or an output writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileView {
    path: String,
    format: FormatView,
}

/// How a file is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FormatView {
    /// Apache Parquet.
    Parquet,
    /// Comma-separated text.
    Csv,
}

impl FileView {
    /// The file at `path`, CSV when its extension says so and Parquet otherwise.
    pub(crate) fn chosen(path: &Path) -> Self {
        Self {
            path: path.to_string_lossy().into_owned(),
            format: if crate::dialog::is_csv(path) {
                FormatView::Csv
            } else {
                FormatView::Parquet
            },
        }
    }

    fn of(file: &File) -> Self {
        Self {
            path: file.path.clone(),
            format: match file.format {
                Format::Parquet => FormatView::Parquet,
                Format::Csv => FormatView::Csv,
            },
        }
    }

    fn file(&self) -> File {
        File {
            path: self.path.clone(),
            format: match self.format {
                FormatView::Parquet => Format::Parquet,
                FormatView::Csv => Format::Csv,
            },
        }
    }
}

/// One value of a Parameters node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParameterView {
    name: String,
    dtype: String,
    value: String,
}

/// The bounds of a node's box: where it is and, once resized, its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundsView {
    x: i32,
    y: i32,
    width: Option<u32>,
    height: Option<u32>,
}

impl BoundsView {
    const fn of(bounds: NodeBounds) -> Self {
        Self {
            x: bounds.position.x,
            y: bounds.position.y,
            width: match bounds.size {
                Some(size) => Some(size.width),
                None => None,
            },
            height: match bounds.size {
                Some(size) => Some(size.height),
                None => None,
            },
        }
    }

    /// The bounds this asks for.
    ///
    /// # Errors
    ///
    /// When it gives only one of a width and a height: a size has both, or neither while the box
    /// takes the size its content needs.
    fn bounds(self) -> Result<NodeBounds, ErrorView> {
        let size = match (self.width, self.height) {
            (Some(width), Some(height)) => Some(Size { width, height }),
            (None, None) => None,
            _ => {
                return Err(ErrorView::new(
                    "placing the box: a size gives both its width and its height",
                ));
            }
        };
        Ok(NodeBounds {
            position: CanvasPosition {
                x: self.x,
                y: self.y,
            },
            size,
        })
    }
}

/// One node as the canvas draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeBoxView {
    id: String,
    name: String,
    kind: NodeKindView,
    /// What the node is set to, in a few words.
    summary: String,
    slots: Vec<SlotStateView>,
    /// For a transform, what may feed a new input; `None` for other kinds.
    new_input: Option<Vec<FeedView>>,
    /// The columns of the table the node gives or would write, when they are known.
    columns: Option<Vec<NamedDtypeView>>,
    /// A Parameters node's values; empty for other kinds.
    parameters: Vec<ParameterView>,
    file: Option<FileView>,
    /// What keeps the node from being worked out, in words.
    problems: Vec<String>,
    bounds: Option<BoundsView>,
}

/// The graph as the canvas draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphView {
    revision: u64,
    layout_revision: u64,
    /// Every node, each after the nodes it reads.
    nodes: Vec<NodeBoxView>,
    /// The dtypes a parameter may have.
    parameter_dtypes: Vec<&'static str>,
}

fn file_name(file: Option<&File>) -> String {
    file.map_or_else(
        || "No file chosen".to_owned(),
        |file| {
            Path::new(&file.path).file_name().map_or_else(
                || file.path.clone(),
                |name| name.to_string_lossy().into_owned(),
            )
        },
    )
}

fn count(number: usize, one: &str, many: &str) -> String {
    if number == 1 {
        format!("1 {one}")
    } else {
        format!("{number} {many}")
    }
}

fn summary(session: &Session, id: &NodeId, body: &Body) -> String {
    match body {
        Body::Source { file } | Body::Output { file, .. } => file_name(file.as_ref()),
        Body::Transform { .. } => session
            .document(id)
            .map_or_else(String::new, |(document, _)| {
                count(document.steps().len(), "step", "steps")
            }),
        Body::Parameters { values } => count(values.len(), "value", "values"),
    }
}

fn problem_text(problem: &Problem, session: &Session) -> String {
    let named = |node: &NodeId| {
        session
            .graph()
            .node(node)
            .map_or_else(|| node.to_string(), |read| read.name().to_string())
    };
    match problem {
        Problem::NoTableGiven { from, .. } => format!("{} gives no table yet", named(from)),
        other => other.to_string(),
    }
}

fn graph_view_of(session: &Session, workings: &Workings) -> GraphView {
    let graph = session.graph();
    let nodes = graph
        .order()
        .into_iter()
        .filter_map(|id| graph.node(id).map(|node| (id, node)))
        .map(|(id, node)| {
            let worked = workings.node(id);
            let slots = node
                .slots()
                .into_iter()
                .map(|(slot, kind, from)| SlotStateView {
                    slot: SlotView::of(&slot),
                    takes: TakesView::of(kind),
                    from: from.map(ReferenceView::of),
                    feeds: graph
                        .feeds(id, Some(kind))
                        .iter()
                        .map(FeedView::of)
                        .collect(),
                })
                .collect();
            let (parameters, file) = match node.body() {
                Body::Parameters { values } => (
                    values
                        .iter()
                        .map(|(name, value)| ParameterView {
                            name: name.to_string(),
                            dtype: value.dtype.clone(),
                            value: value.value.clone(),
                        })
                        .collect(),
                    None,
                ),
                Body::Source { file } | Body::Output { file, .. } => {
                    (Vec::new(), file.as_ref().map(FileView::of))
                }
                Body::Transform { .. } => (Vec::new(), None),
            };
            NodeBoxView {
                id: id.to_string(),
                name: node.name().to_string(),
                kind: NodeKindView::of(node.kind()),
                summary: summary(session, id, node.body()),
                slots,
                new_input: (node.kind() == Kind::Transform)
                    .then(|| graph.feeds(id, None).iter().map(FeedView::of).collect()),
                columns: worked
                    .and_then(|worked| worked.columns.as_deref())
                    .map(NamedDtypeView::of_columns),
                parameters,
                file,
                problems: worked.map_or_else(Vec::new, |worked| {
                    worked
                        .problems
                        .iter()
                        .map(|problem| problem_text(problem, session))
                        .collect()
                }),
                bounds: session.layout().bounds(id).map(BoundsView::of),
            }
        })
        .collect();
    GraphView {
        revision: session.graph_revision(),
        layout_revision: session.layout_revision(),
        nodes,
        parameter_dtypes: dageist_engine_contract::PARAMETER_DTYPES.to_vec(),
    }
}

/// The graph the host holds, worked out, as the canvas draws it.
pub fn graph_view(workspace: &Workspace) -> Result<GraphView, ErrorView> {
    let snapshot = workspace.worked_snapshot();
    let request = Work::Graph.request();
    let context = workspace.engine_context(&request);
    let (workings, stage) = snapshot.session.work_out_cached(context, &snapshot.cache)?;
    let graph = graph_view_of(&snapshot.session, &workings);
    snapshot.publish(workspace, stage);
    Ok(graph)
}

fn unknown(error: impl std::fmt::Display) -> ErrorView {
    ErrorView::of(ErrorKind::UnknownName, error.to_string())
}

/// `id` parsed as a node id.
pub(crate) fn known_id(id: &str) -> Result<NodeId, ErrorView> {
    NodeId::new(id).map_err(unknown)
}

fn input_name(name: &str) -> Result<InputName, ErrorView> {
    InputName::new(name).map_err(unknown)
}

/// One edit of the graph, as the view sends it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "edit", rename_all = "camelCase", deny_unknown_fields)]
pub enum GraphEditRequest {
    /// Adds a node of `kind`, reading the table of `follows` when it is given, named `name` or
    /// after its kind. The host mints its id.
    Add {
        kind: NodeKindView,
        follows: Option<String>,
        #[serde(default)]
        name: Option<String>,
    },
    /// Removes a node and clears every reference to it.
    Remove { node: String },
    /// Gives a node another name.
    Rename { node: String, name: String },
    /// Sets or clears the file of a source or an output.
    SetFile {
        node: String,
        file: Option<FileView>,
    },
    /// Fills a slot.
    Connect {
        node: String,
        slot: SlotView,
        from: ReferenceView,
    },
    /// Adds an input to a transform, named after what feeds it, and fills it.
    ConnectNew { node: String, from: ReferenceView },
    /// Empties a slot.
    Disconnect { node: String, slot: SlotView },
    /// Adds a named input to a transform, not connected.
    AddInput {
        node: String,
        name: String,
        takes: TakesView,
    },
    /// Removes a named input from a transform.
    RemoveInput { node: String, name: String },
    /// Sets one value of a Parameters node, adding it when it is new.
    SetParameter {
        node: String,
        name: String,
        dtype: String,
        value: String,
    },
    /// Removes one value of a Parameters node.
    RemoveParameter { node: String, name: String },
}

impl GraphEditRequest {
    /// The edit this request asks for.
    ///
    /// # Errors
    ///
    /// When it names a node id, an input or a parameter that is not a name of its kind. A name
    /// the graph lacks is the graph's refusal, not an error.
    fn edit(&self) -> Result<Edit, ErrorView> {
        Ok(match self {
            Self::Add {
                kind,
                follows,
                name,
            } => Edit::Add {
                id: NodeId::mint(),
                kind: kind.kind(),
                follows: follows.as_deref().map(known_id).transpose()?,
                name: name
                    .as_deref()
                    .map(Name::new)
                    .transpose()
                    .map_err(|error| ErrorView::new(error.to_string()))?,
            },
            Self::Remove { node } => Edit::Remove {
                node: known_id(node)?,
            },
            Self::Rename { node, name } => Edit::Rename {
                node: known_id(node)?,
                name: Name::new(name).map_err(|error| ErrorView::new(error.to_string()))?,
            },
            Self::SetFile { node, file } => Edit::SetFile {
                node: known_id(node)?,
                file: file.as_ref().map(FileView::file),
            },
            Self::Connect { node, slot, from } => Edit::Connect {
                node: known_id(node)?,
                slot: slot.slot()?,
                from: from.reference()?,
            },
            Self::ConnectNew { node, from } => Edit::ConnectNew {
                node: known_id(node)?,
                from: from.reference()?,
            },
            Self::Disconnect { node, slot } => Edit::Disconnect {
                node: known_id(node)?,
                slot: slot.slot()?,
            },
            Self::AddInput { node, name, takes } => Edit::AddInput {
                node: known_id(node)?,
                name: input_name(name)?,
                kind: takes.kind(),
            },
            Self::RemoveInput { node, name } => Edit::RemoveInput {
                node: known_id(node)?,
                name: input_name(name)?,
            },
            Self::SetParameter {
                node,
                name,
                dtype,
                value,
            } => Edit::SetParameter {
                node: known_id(node)?,
                name: ParameterName::new(name.as_str()).map_err(unknown)?,
                parameter: Parameter {
                    dtype: dtype.clone(),
                    value: value.clone(),
                },
            },
            Self::RemoveParameter { node, name } => Edit::RemoveParameter {
                node: known_id(node)?,
                name: ParameterName::new(name.as_str()).map_err(unknown)?,
            },
        })
    }
}

/// What an edit of the graph came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GraphEditAnswerView {
    /// The edit was made: the graph at its new revision, and the node it added, if any.
    Edited {
        graph: GraphView,
        added: Option<String>,
    },
    /// The graph refused the edit and is still at `revision`.
    Refused { revision: u64, message: String },
}

fn stale(stale: dageist::Stale, what: &str) -> ErrorView {
    ErrorView::of(ErrorKind::Stale, format!("the {what} {stale}"))
}

/// Makes `request` on the graph at `revision` and answers with the edited graph, or why the
/// graph refused the edit.
///
/// # Errors
///
/// When the graph is at another revision (`stale`), or the request names something that is not
/// a name of its kind (`unknownName`).
pub fn edit_graph_view(
    workspace: &Workspace,
    revision: u64,
    request: &GraphEditRequest,
) -> Result<GraphEditAnswerView, ErrorView> {
    edit_graph_with_worked(workspace, revision, request, |session, cache| {
        let context = Work::Graph.request();
        session
            .work_out_cached(workspace.engine_context(&context), cache)
            .map(|(workings, stage)| (workings, Some(stage)))
    })
}

#[cfg(test)]
fn edit_graph_view_with(
    workspace: &Workspace,
    revision: u64,
    request: &GraphEditRequest,
    work_out: impl Fn(&Session) -> Result<Workings, EngineError>,
) -> Result<GraphEditAnswerView, ErrorView> {
    edit_graph_with_worked(workspace, revision, request, |session, _| {
        work_out(session).map(|workings| (workings, None))
    })
}

fn edit_graph_with_worked(
    workspace: &Workspace,
    revision: u64,
    request: &GraphEditRequest,
    work_out: impl Fn(&Session, &WorkedCache) -> Result<WorkedView, EngineError>,
) -> Result<GraphEditAnswerView, ErrorView> {
    let edit = request.edit()?;
    let WorkedSnapshot {
        session: mut prior,
        generation,
        cache,
    } = workspace.worked_snapshot();
    loop {
        let mut candidate = prior.clone();
        let added = match candidate
            .edit_graph(revision, &edit)
            .map_err(|error| stale(error, "graph"))?
        {
            Ok(added) => added,
            Err(refused) => {
                return Ok(GraphEditAnswerView::Refused {
                    revision: prior.graph_revision(),
                    message: refused.to_string(),
                });
            }
        };
        let (workings, mut stage) = work_out(&candidate, &cache)?;
        let graph = graph_view_of(&candidate, &workings);
        let cache_ready = stage
            .as_mut()
            .is_some_and(WorkedCacheStage::revalidate_files);
        let mut session = workspace.lock();
        if session.graph_revision() != revision {
            return Err(stale(
                dageist::Stale {
                    asked: revision,
                    current: session.graph_revision(),
                },
                "graph",
            ));
        }
        if workspace.preparations.generation() != generation {
            return Err(ErrorView::of(
                ErrorKind::Stale,
                "the workspace changed while working out the graph edit",
            ));
        }
        // Graph, layout and document edits have separate revisions within one workspace.
        // If an independent edit won, use its state when preparing this graph again.
        if session.layout_revision() != prior.layout_revision()
            || prior.graph().nodes().any(|(node, _)| {
                session.document(node).map(|(_, revision)| revision)
                    != prior.document(node).map(|(_, revision)| revision)
            })
        {
            prior = session.clone();
            continue;
        }
        let message = dageist::graph_message(&edit, prior.graph(), candidate.graph());
        workspace.save_candidate(&mut session, candidate, &message)?;
        if cache_ready && let Some(stage) = &mut stage {
            cache.publish(stage, workspace.engine());
        }
        workspace
            .preparations
            .schedule_graph(workspace.preparation_session(), &prior, &session);
        return Ok(GraphEditAnswerView::Edited {
            graph,
            added: added.map(|node| node.to_string()),
        });
    }
}

/// The revision the layout is at after the bounds of a box were set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutRevisionView {
    layout_revision: u64,
}

/// Sets the bounds of the box of `node`, on the layout at `revision`.
///
/// When the save fails, the session keeps the new bounds, so the next save will include the move.
///
/// # Errors
///
/// When the layout is at another revision (`stale`), or the graph has no such node
/// (`unknownName`).
pub fn set_bounds_view(
    workspace: &Workspace,
    revision: u64,
    node: &str,
    bounds: BoundsView,
) -> Result<LayoutRevisionView, ErrorView> {
    let node = known_id(node)?;
    let bounds = bounds.bounds()?;
    let mut session = workspace.lock();
    session
        .set_bounds(revision, &node, bounds)
        .map_err(|error| stale(error, "layout"))?
        .map_err(unknown)?;
    workspace.save(&session, &dageist::move_message(session.graph(), &node))?;
    Ok(LayoutRevisionView {
        layout_revision: session.layout_revision(),
    })
}

/// Opens the workspace on disk in `folder` in place of the one the host holds, and reports its
/// graph, worked out. Its revisions start where no view of the workspace let go can be, so an edit
/// sent from such a view is stale.
///
/// # Errors
///
/// When `folder` holds no workspace this application reads.
pub fn open_workspace_view(workspace: &Workspace, folder: &str) -> Result<GraphView, ErrorView> {
    workspace.open_with_worked(
        Path::new(folder),
        crate::document::first_revision(std::time::SystemTime::now()),
        |session, cache| {
            let request = Work::Graph.request();
            session
                .work_out_cached(workspace.engine_context(&request), cache)
                .map(|(workings, stage)| (workings, Some(stage)))
        },
    )
}

#[cfg(test)]
fn open_workspace_view_with(
    workspace: &Workspace,
    folder: &str,
    work_out: impl FnOnce(&Session) -> Result<Workings, EngineError>,
) -> Result<GraphView, ErrorView> {
    workspace.open(
        Path::new(folder),
        crate::document::first_revision(std::time::SystemTime::now()),
        work_out,
    )
}

// -- Tauri commands ------------------------------------------------------------------------

/// Reports the graph, worked out.
#[tauri::command]
pub async fn graph<R: Runtime>(app: AppHandle<R>) -> Result<GraphView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        graph_view(&workspace)
    })
    .await
}

/// Makes `edit` on the graph, which must be at `revision`.
#[tauri::command]
pub async fn edit_graph<R: Runtime>(
    app: AppHandle<R>,
    revision: u64,
    edit: GraphEditRequest,
) -> Result<GraphEditAnswerView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        edit_graph_view(&workspace, revision, &edit)
    })
    .await
}

/// Places the box of `node` on the layout, which must be at `revision`. The edit is saved to the
/// workspace on disk, which takes the blocking pool and not the executor.
#[tauri::command]
pub async fn set_node_bounds<R: Runtime>(
    app: AppHandle<R>,
    revision: u64,
    node: String,
    bounds: BoundsView,
) -> Result<LayoutRevisionView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        set_bounds_view(&workspace, revision, &node, bounds)
    })
    .await
}

/// Opens the workspace on disk in `folder` in place of the one held.
#[tauri::command]
pub async fn open_workspace<R: Runtime>(
    app: AppHandle<R>,
    folder: String,
) -> Result<GraphView, ErrorView> {
    crate::native_ipc::blocking(move || {
        let workspace = app.state::<Workspace>();
        open_workspace_view(&workspace, &folder)
    })
    .await
}

#[cfg(test)]
pub(crate) mod tests;
