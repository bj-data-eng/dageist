//! The bounds of each node on the canvas, kept apart from the graph so that
//! moving a node is not a change to what the pipeline does.

use std::collections::BTreeMap;

use crate::graph::Graph;
use crate::names::NodeId;

/// A node's canvas position: where its top-left corner is on the canvas, in canvas units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CanvasPosition {
    /// Rightwards.
    pub x: i32,
    /// Downwards.
    pub y: i32,
}

/// A node's width and height, in canvas units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    /// Across.
    pub width: u32,
    /// Down.
    pub height: u32,
}

/// One node's bounds: its position on the canvas, and its size once it has been resized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeBounds {
    /// Where its top-left corner is.
    pub position: CanvasPosition,
    /// Its size, or `None` while it takes the size its content needs.
    pub size: Option<Size>,
}

/// The layout of a graph: the bounds of each node that has been given any. A
/// node with no bounds is positioned by whoever draws it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    bounds: BTreeMap<NodeId, NodeBounds>,
}

/// The graph has no node with this id, so it has no node bounds to set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotInGraph(pub NodeId);

impl std::fmt::Display for NotInGraph {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "there is no node {}", self.0)
    }
}

impl std::error::Error for NotInGraph {}

impl Layout {
    /// A layout with no bounds.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The bounds of `node`, when it has been given any.
    #[must_use]
    pub fn bounds(&self, node: &NodeId) -> Option<NodeBounds> {
        self.bounds.get(node).copied()
    }

    /// Every node's bounds, by node id.
    pub fn all_bounds(&self) -> impl Iterator<Item = (&NodeId, &NodeBounds)> {
        self.bounds.iter()
    }

    /// Sets the bounds of `node`, a node of `graph`.
    ///
    /// # Errors
    ///
    /// When `graph` has no node `node`.
    pub fn set(
        &mut self,
        graph: &Graph,
        node: &NodeId,
        bounds: NodeBounds,
    ) -> Result<(), NotInGraph> {
        if graph.node(node).is_none() {
            return Err(NotInGraph(node.clone()));
        }
        self.bounds.insert(node.clone(), bounds);
        Ok(())
    }

    /// Drops the bounds of nodes `graph` does not have.
    pub fn keep_to(&mut self, graph: &Graph) {
        self.bounds.retain(|node, _| graph.node(node).is_some());
    }
}
