//! The session: the graph being edited, its layout, and each transform's step
//! document, each at a revision of its own.
//!
//! An edit names a revision and is refused as stale when what it edits is at
//! another one, so that an edit is only made on the state it names. The graph,
//! the layout and each document count their revisions apart: moving a node does not make an open
//! step edit stale, and editing one transform's steps does not make an edit of the graph stale.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use dageist_editor::document::{Document, DocumentRefusal, ReadError};
use dageist_engine_contract::TimeZonePolicy;
use dageist_graph::{Edit, EditError, Graph, Kind, Layout, NodeBounds, NodeId, NotInGraph};
use dageist_workspace::Saved;

/// An edit made against a revision that is no longer the current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stale {
    /// The revision the edit was made against.
    pub asked: u64,
    /// The revision it is at now.
    pub current: u64,
}

impl fmt::Display for Stale {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "it is at revision {} now, not {}",
            self.current, self.asked
        )
    }
}

impl std::error::Error for Stale {}

/// Why a transform's document could not be edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentError {
    /// The graph has no transform with this id.
    NoSuchTransform(NodeId),
    /// The document has moved on to another revision.
    Stale(Stale),
}

impl fmt::Display for DocumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchTransform(node) => write!(formatter, "there is no transform {node}"),
            Self::Stale(stale) => write!(formatter, "the document {stale}"),
        }
    }
}

impl std::error::Error for DocumentError {}

/// Why what a workspace saved is not a session.
#[derive(Debug)]
pub enum SavedError {
    /// A transform's steps are not a document the engine reads.
    UnreadSteps {
        /// The transform.
        node: NodeId,
        /// Why its steps were not read.
        error: ReadError,
    },
    /// Steps are saved for a node that is not a transform of the graph.
    NotATransform(NodeId),
}

impl fmt::Display for SavedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnreadSteps { node, error } => write!(formatter, "the steps of {node}: {error}"),
            Self::NotATransform(node) => {
                write!(
                    formatter,
                    "steps are saved for {node}, which is not a transform"
                )
            }
        }
    }
}

impl std::error::Error for SavedError {}

/// A transform's step document and the revision it is at.
#[derive(Debug, Clone)]
struct Held {
    document: Document,
    revision: u64,
    /// The revision of the last edit that changed more than the writer of the query, which is the
    /// revision of the rows that the query gives.
    rows_revision: u64,
}

/// What the session holds while a graph is edited.
#[derive(Debug, Clone)]
pub struct Session {
    graph: Graph,
    graph_revision: u64,
    layout: Layout,
    layout_revision: u64,
    documents: BTreeMap<NodeId, Held>,
    first_revision: u64,
    folder: Option<PathBuf>,
}

/// The document a transform starts with: no steps.
fn no_steps() -> Document {
    Document::new(Vec::new()).unwrap_or_else(|refusal: DocumentRefusal| {
        unreachable!("a document with no steps is a document: {refusal}")
    })
}

impl Session {
    /// A session with an empty graph. The graph, the layout and every
    /// document start at `first_revision` and count up from it by one with
    /// each edit; a host starts each session at a revision a view of an
    /// earlier session cannot hold.
    #[must_use]
    pub fn new(first_revision: u64) -> Self {
        Self {
            graph: Graph::new(),
            graph_revision: first_revision,
            layout: Layout::new(),
            layout_revision: first_revision,
            documents: BTreeMap::new(),
            first_revision,
            folder: None,
        }
    }

    /// The same session, of the workspace in `folder`, which a relative path of a reader is
    /// inside.
    #[must_use]
    pub fn in_folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.folder = Some(folder.into());
        self
    }

    /// The folder of the session's workspace, and `None` for a session of no workspace.
    #[must_use]
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// The graph.
    #[must_use]
    pub const fn graph(&self) -> &Graph {
        &self.graph
    }

    /// The revision the graph is at.
    #[must_use]
    pub const fn graph_revision(&self) -> u64 {
        self.graph_revision
    }

    /// The layout.
    #[must_use]
    pub const fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The revision the layout is at.
    #[must_use]
    pub const fn layout_revision(&self) -> u64 {
        self.layout_revision
    }

    /// The step document of the transform `node` and the revision it is at.
    #[must_use]
    pub fn document(&self, node: &NodeId) -> Option<(&Document, u64)> {
        self.documents
            .get(node)
            .map(|held| (&held.document, held.revision))
    }

    /// The document of the transform `node` with the revision of the last edit that changed more
    /// than the writer of its query. A writer changes no row, so an edit of it alone keeps what
    /// was made of the query.
    pub(crate) fn query(&self, node: &NodeId) -> Option<(&Document, u64)> {
        self.documents
            .get(node)
            .map(|held| (&held.document, held.rows_revision))
    }

    /// Whether `live` is at the graph revision and at the revision of every transform's
    /// document that this session had, so that work done on this session holds for `live`.
    #[must_use]
    pub fn same_work(&self, live: &Self) -> bool {
        self.graph_revision == live.graph_revision
            && self.graph.nodes().all(|(node, _)| {
                self.document(node).map(|(_, revision)| revision)
                    == live.document(node).map(|(_, revision)| revision)
            })
    }

    fn check(asked: u64, current: u64) -> Result<(), Stale> {
        if asked == current {
            Ok(())
        } else {
            Err(Stale { asked, current })
        }
    }

    /// Makes `edit` on the graph, which must be at `revision`, and gives the
    /// node it added, if any. A transform it adds starts with no steps; a
    /// node it removes takes its document and its bounds in the layout with
    /// it. A refused edit leaves the session as it was.
    ///
    /// # Errors
    ///
    /// When the graph is at another revision. The inner result is the
    /// graph's answer: the node added, or why the edit was refused.
    pub fn edit_graph(
        &mut self,
        revision: u64,
        edit: &Edit,
    ) -> Result<Result<Option<NodeId>, EditError>, Stale> {
        Self::check(revision, self.graph_revision)?;
        let edited = match self.graph.edit(edit) {
            Ok(edited) => edited,
            Err(error) => return Ok(Err(error)),
        };
        self.graph = edited.graph;
        self.graph_revision += 1;
        if let Some(added) = &edited.added
            && self.graph.node(added).map(dageist_graph::Node::kind) == Some(Kind::Transform)
        {
            self.documents.insert(
                added.clone(),
                Held {
                    document: no_steps(),
                    revision: self.first_revision,
                    rows_revision: self.first_revision,
                },
            );
        }
        self.documents
            .retain(|node, _| self.graph.node(node).is_some());
        if self
            .layout
            .all_bounds()
            .any(|(node, _)| self.graph.node(node).is_none())
        {
            self.layout.keep_to(&self.graph);
            self.layout_revision += 1;
        }
        Ok(Ok(edited.added))
    }

    /// Sets the node bounds of `node`, on the layout at `revision`.
    ///
    /// # Errors
    ///
    /// When the layout is at another revision. The inner result says
    /// whether the graph has the node.
    pub fn set_bounds(
        &mut self,
        revision: u64,
        node: &NodeId,
        bounds: NodeBounds,
    ) -> Result<Result<(), NotInGraph>, Stale> {
        Self::check(revision, self.layout_revision)?;
        let set = self.layout.set(&self.graph, node, bounds);
        if set.is_ok() {
            self.layout_revision += 1;
        }
        Ok(set)
    }

    /// What a workspace saves of the session: the graph, the layout, and each transform's
    /// document as the string [`Document::write_indented`] gives, which diffs line by line.
    #[must_use]
    pub fn saved(&self) -> Saved {
        Saved {
            graph: self.graph.clone(),
            layout: self.layout.clone(),
            documents: self
                .documents
                .iter()
                .map(|(node, held)| (node.clone(), held.document.write_indented()))
                .collect(),
        }
    }

    /// A session holding what a workspace saved, with every revision starting at
    /// `first_revision`. A transform the workspace holds no steps for starts with none. The
    /// steps are read with the time zones of their dtypes under `policy`, which is the one the
    /// engine that runs them resolves time zones under.
    ///
    /// # Errors
    ///
    /// When a transform's steps are not a document the engine reads, or steps are saved for a
    /// node that is not a transform of the graph.
    pub fn from_saved(
        saved: Saved,
        first_revision: u64,
        policy: TimeZonePolicy,
    ) -> Result<Self, SavedError> {
        let Saved {
            graph,
            layout,
            mut documents,
        } = saved;
        let mut held = BTreeMap::new();
        for (node, entry) in graph.nodes() {
            if entry.kind() != Kind::Transform {
                continue;
            }
            let document = match documents.remove(node) {
                Some(string) => {
                    Document::read(&string, policy).map_err(|error| SavedError::UnreadSteps {
                        node: node.clone(),
                        error,
                    })?
                }
                None => no_steps(),
            };
            held.insert(
                node.clone(),
                Held {
                    document,
                    revision: first_revision,
                    rows_revision: first_revision,
                },
            );
        }
        if let Some(node) = documents.into_keys().next() {
            return Err(SavedError::NotATransform(node));
        }
        Ok(Self {
            graph,
            graph_revision: first_revision,
            layout,
            layout_revision: first_revision,
            documents: held,
            first_revision,
            folder: None,
        })
    }

    /// Makes an edit on the document of the transform `node`, which must be
    /// at `revision`: `make` gives the edited document or refuses, and an
    /// edited document is held at the next revision, which is given.
    ///
    /// # Errors
    ///
    /// When the graph has no such transform or its document is at another
    /// revision. The inner result is `make`'s refusal, when it refused.
    pub fn edit_document<E>(
        &mut self,
        node: &NodeId,
        revision: u64,
        make: impl FnOnce(&Document) -> Result<Document, E>,
    ) -> Result<Result<u64, E>, DocumentError> {
        let held = self
            .documents
            .get_mut(node)
            .ok_or_else(|| DocumentError::NoSuchTransform(node.clone()))?;
        Self::check(revision, held.revision).map_err(DocumentError::Stale)?;
        Ok(make(&held.document).map(|document| {
            let writer_alone = document != held.document
                && document.without_writer() == held.document.without_writer();
            held.document = document;
            held.revision += 1;
            if !writer_alone {
                held.rows_revision = held.revision;
            }
            held.revision
        }))
    }
}
