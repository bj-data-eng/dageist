//! A dageist graph's workspace: a folder of text files in a git repository, where every edit is
//! saved as a commit.
//!
//! A workspace holds `workspace.json` with the version of its format, `layout.json` with the node
//! bounds of every node, and a folder for each node under `nodes/`, named by the node's id, which
//! holds `node.json` and, for a transform, `steps.json`, its step document. Its `.dageist/` folder
//! holds the application's own state, and its `data/` folder the data files its sources read;
//! neither is committed. While a workspace is open, it holds a lock on `.dageist/lock`, so another
//! opening of it, here or in another process, is refused until it is closed.
//! [`Workspace::create_from_folder`] makes a workspace from such files in a folder that is not a
//! repository, such as a sample shipped with the application.
//!
//! The files are JSON, laid out two spaces deep. A reader refuses an unknown field, a missing
//! value, a repeated key and a file outside the format. The error names the path of the file. The
//! layout is a file of its own, so moving a node changes the layout file and no file of a node.
//!
//! [`Workspace::save`] writes a graph, its layout and its documents as those files and commits
//! them as one commit on the branch, then makes the files on disk match it. Saving and committing
//! use the branch's latest commit as the authority. [`SaveError`] distinguishes an uncommitted
//! save from a failure after that commit already holds the requested state. [`Workspace::open`]
//! repairs the files and index from the commit and reads the graph back by making the edits
//! that build it, so a graph read from a workspace passes the checks every edit passes.
//!
//! git keeps each new object as a file of its own until it is packed. An edit writes about five of
//! them: the changed file, each folder above it and the commit. A workspace packs the objects
//! written since the last pack after every [`Options::pack_every`] commits, 100 by default. Each
//! file's version is a delta against the version before it. [`Workspace::close`] packs what the
//! refs, git's index, the pseudo refs and the reflogs reach into one pack. A process that ends
//! without a close leaves its objects since the last pack as files of their own. The next pack, at
//! a close or by the interval, packs them whole.
//!
//! A node's [history](Workspace::history) is the commits that changed its folder, read from the
//! branch's one line of commits.

#![forbid(unsafe_code)]

mod files;
mod store;

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use dageist_graph::{Graph, Layout, NodeId};

pub use store::{Author, Change, Options, Workspace};

/// What a workspace saves and opens: a graph, the layout of its node bounds, and the step document
/// of each transform, as the text form the engine reads and writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saved {
    /// The graph.
    pub graph: Graph,
    /// The canvas position and node bounds of its nodes.
    pub layout: Layout,
    /// Each transform's step document, by the transform's id.
    pub documents: BTreeMap<NodeId, String>,
}

/// A save failure and whether the branch already holds the requested workspace state.
#[derive(Debug)]
pub enum SaveError {
    /// The requested state could not be confirmed as the branch's latest commit.
    BeforeCommit(WorkspaceError),
    /// The branch holds the requested state. Finishing this save failed.
    AfterCommit {
        /// The branch's latest commit, in hexadecimal.
        commit: String,
        /// The original failure.
        cause: WorkspaceError,
    },
}

impl SaveError {
    fn into_cause(self) -> WorkspaceError {
        match self {
            Self::BeforeCommit(cause) | Self::AfterCommit { cause, .. } => cause,
        }
    }

    fn cause(&self) -> &WorkspaceError {
        match self {
            Self::BeforeCommit(cause) | Self::AfterCommit { cause, .. } => cause,
        }
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.cause(), formatter)
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.cause())
    }
}

/// Why a workspace could not be made, opened, saved or read.
#[derive(Debug)]
pub enum WorkspaceError {
    /// The folder a workspace is made in already holds something.
    NotEmpty(PathBuf),
    /// The workspace in this folder is open already, in this application or another.
    Held(PathBuf),
    /// A file on disk could not be read or written.
    Io {
        /// The file or folder.
        path: PathBuf,
        /// What went wrong.
        message: String,
    },
    /// The repository could not be read or written.
    Git {
        /// What was being done.
        context: &'static str,
        /// What went wrong.
        message: String,
    },
    /// The branch has no commit, so there is no workspace to open.
    NoCommit,
    /// The workspace is written in another version of the format.
    Version(u32),
    /// A file of the workspace is not of its format, or describes a graph no edit could make.
    Format {
        /// The file, by its path in the workspace.
        path: String,
        /// Why.
        message: String,
    },
    /// A document is held for a node that is not a transform of the graph.
    NotATransform(NodeId),
    /// A data file's path is relative, which a workspace would read against itself.
    RelativePath {
        /// The source or output.
        node: NodeId,
        /// The path.
        path: String,
    },
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotEmpty(path) => write!(
                formatter,
                "{} already holds files, so no workspace is made there",
                path.display()
            ),
            Self::Held(path) => write!(
                formatter,
                "the workspace in {} is open in another dageist; close it there to open it here",
                path.display()
            ),
            Self::Io { path, message } => write!(formatter, "{}: {message}", path.display()),
            Self::Git { context, message } => write!(formatter, "{context}: {message}"),
            Self::NoCommit => formatter.write_str("the workspace's branch has no commit"),
            Self::Version(version) => write!(
                formatter,
                "the workspace is written in version {version} of its format, and this reads \
                 version {}",
                files::VERSION
            ),
            Self::Format { path, message } => write!(formatter, "{path}: {message}"),
            Self::NotATransform(node) => write!(
                formatter,
                "a document is held for {node}, which is not a transform of the graph"
            ),
            Self::RelativePath { node, path } => write!(
                formatter,
                "the file of {node} is at {path:?}, which is not an absolute path"
            ),
        }
    }
}

impl std::error::Error for WorkspaceError {}

/// A workspace can be held by a host that answers on several threads, one at a time.
const _: () = {
    const fn sendable<T: Send>() {}
    sendable::<Workspace>();
};
