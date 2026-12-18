//! Layout shared by writers and readers of the generated documents cache.

use std::path::Path;

/// The document columns every generated table starts with.
pub const DOCUMENT_COLUMNS: [&str; 8] = [
    "document_id",
    "timestamp",
    "step_from",
    "step_to",
    "workflow_from",
    "workflow_to",
    "doctype",
    "date_of_receipt",
];

/// The filename for one numbered partition of a generated documents table.
#[must_use]
pub fn partition_file_name(index: usize) -> String {
    format!("documents-{index:04}.parquet")
}

/// Reports whether `directory` holds a generated documents table.
///
/// A new table appears in `directory` only once it is complete, so this is
/// not true for a table that is still being written into an empty directory or
/// whose writing was interrupted.
#[must_use]
pub fn documents_generated(directory: &Path) -> bool {
    directory.join(partition_file_name(0)).is_file()
}
