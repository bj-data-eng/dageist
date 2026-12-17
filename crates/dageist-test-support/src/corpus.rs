//! The timing corpus: the steps of a document-timing transform, the seven document rows they run
//! on and the tables connected to them, as a workspace's files.
//!
//! The corpus is test data, not code. Its one copy is in this package's `corpus/timing`: the
//! adapter's, the harness's, the editor's and the host's tests read it from here, and the host's
//! snapshots for the view are written from it.

use std::path::{Path, PathBuf};

/// The steps of the corpus's transform, as the contents of their file.
const TIMING_STEPS: &str =
    include_str!("../corpus/timing/nodes/00000000-0000-7000-8000-000000000006/steps.json");

/// The corpus as a workspace's files: its graph, its nodes and its tables under `data/`.
#[must_use]
pub fn timing_corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("corpus")
        .join("timing")
}

/// The file `name` of the corpus's tables, such as `documents.parquet`.
#[must_use]
pub fn timing_table(name: &str) -> PathBuf {
    timing_corpus().join("data").join(name)
}

/// The steps of the corpus's transform, as the text form of a step document.
#[must_use]
pub fn timing_steps() -> &'static str {
    TIMING_STEPS
}
