//! The gallery of the step editor, `samples/gallery`, as the host reports it.
//!
//! Each transform of the gallery is an example of what the step editor draws. The bridge serves a
//! copy of the folder, and the gallery page of the view draws its transforms, one group at a time.
//! The snapshot here holds the documents and how each step ends, so that a test of the view finds a
//! part of the editor that no example draws. It holds no rows: Polars promises no order for those
//! of a join or of a group.

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use serde_json::{Value, json};

    use crate::graph::graph_view;
    use crate::graph::tests::folder;
    use crate::graph::workspace::Workspace;
    use crate::snapshot;

    /// The gallery's folder in the repository.
    fn files() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("samples")
            .join("gallery")
    }

    /// The transform `node` of `workspace`, as the snapshot holds it.
    fn example(workspace: &Workspace, node: &Value) -> Value {
        let id = node["id"].as_str().expect("an id");
        let state = crate::document::document_state_view(workspace, id).expect("a document");
        let state = serde_json::to_value(state).expect("a view");
        let ends: Vec<Value> = state["run"]["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .map(|step| {
                json!({ "outcome": step["outcome"]["status"], "rows": step["count"]["kind"] })
            })
            .collect();
        json!({ "name": node["name"], "document": state["document"], "ends": ends })
    }

    #[test]
    fn the_snapshot_is_what_the_host_reports_of_each_example() {
        let copy = folder();
        let workspace = Workspace::copied(
            &files(),
            &copy,
            0,
            crate::test_support::fixture_engine().clone(),
        )
        .expect("the gallery is a workspace");
        let graph =
            serde_json::to_value(graph_view(&workspace).expect("the graph")).expect("a view");
        let documents: Vec<Value> = graph["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter(|node| node["kind"] == "transform")
            .map(|node| example(&workspace, node))
            .collect();
        // The examples have inputs of their own, which no reader of the snapshot needs.
        snapshot::check(
            &snapshot::GALLERY,
            "gallery.json",
            &json!({ "inputs": [], "documents": documents }),
        );
        workspace.close().expect("closed");
        let _ = std::fs::remove_dir_all(&copy);
    }
}
