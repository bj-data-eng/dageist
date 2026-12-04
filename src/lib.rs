//! Host-independent core of the dageist visual DAG studio.
//!
//! This crate owns application behavior that every host adapter shares. Host
//! adapters, such as `dageist-tauri`, depend on it and translate its contracts
//! for their window system; it never depends on a host.
//!
//! It holds the [`Session`]: the graph being edited (from `dageist-graph`),
//! its layout, and each transform's step document (from `dageist-editor`),
//! each at a revision of its own. [`Session::work_out_cached`] works the graph out
//! node by node through the engine, without reading rows, and reports each
//! node's columns and [problems](Problem).
//!
//! The [`Preparations`] of a workspace keep the working rows of its transforms ready under
//! a key that names the source file and the documents they came from, and refresh them as
//! the session is saved.
//!
//! A session is saved to a [workspace](workspace::Workspace), a folder of files
//! in a git repository, through [`Session::saved`], and opened from one through
//! [`Session::from_saved`]. Every edit is saved as a commit with the words
//! [`graph_message`], [`place_message`] and [`steps_message`] give, by the
//! identity [`unsigned_author`] gives until a developer signs in.

#![forbid(unsafe_code)]

mod messages;
mod preparations;
mod session;
mod source_stamp;
mod walk;
mod worked_cache;

/// The workspace on disk a session is saved to, from `dageist-workspace`.
pub mod workspace {
    pub use dageist_workspace::{
        Author, Change, Options, SaveError, Saved, Workspace, WorkspaceError,
    };
}

pub use messages::{graph_message, place_message, steps_message};
pub use preparations::{CheckedSeed, Preparations, PreparedInput, Request, Seed, WORKING_ROWS};
pub use session::{DocumentError, SavedError, Session, Stale};
pub use walk::{Bindings, Problem, Worked, Workings};
pub use worked_cache::{WorkedCache, WorkedCacheStage};

/// The identity a workspace's commits carry until a developer signs into GitHub in the
/// application. Its address is in the `.invalid` domain, which can never be registered, so no
/// account is credited with its commits.
#[must_use]
pub fn unsigned_author() -> workspace::Author {
    workspace::Author {
        name: "dageist".to_owned(),
        email: "workspace@dageist.invalid".to_owned(),
    }
}

/// Returns the package name of the dageist core.
#[must_use]
pub const fn crate_name() -> &'static str {
    env!("CARGO_PKG_NAME")
}

/// Returns the package version of the dageist core.
#[must_use]
pub const fn crate_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::{crate_name, crate_version};

    #[test]
    fn exposes_crate_identity() {
        assert_eq!(crate_name(), "dageist");
        assert_eq!(crate_version(), "0.1.0");
    }
}
