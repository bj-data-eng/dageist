//! The host's reads, edits and saves over the core's prepared inputs.
//!
//! The preparations' own publication order and generation checks are held in the core, where
//! the scheduler lives. These tests drive what the host adds to them: the report and the edit
//! that seed the prepared rows, the save that refuses an edit, and the engine that ends.

#![cfg(unix)]

use dageist_engine_contract::GraphEngine;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use dageist::{Request, Seed, Session};
use dageist_engine_contract::{EngineContext, Inputs, RequestContext, StepId, TimeZonePolicy};
use dageist_graph::{Edit, File, Format, Kind, NodeId};

use crate::graph::workspace::Workspace;
use crate::node::bindings_of;

mod counted;
mod recovery;
mod save;
mod start;

/// A folder for source files. Publication checks the change times of a source's directories,
/// so within this test process one fixture at a time is held, under a parent outside the
/// system's temporary folder, where other host tests make folders. The parent belongs to the
/// host's test binary alone: a lock held here cannot order another process, such as the core's
/// tests, which keep a parent of their own. A stamp records the change time of `tmp/` too, so
/// every fixture parent the core's and the host's tests use is made before any fixture is
/// stamped; the list matches `FIXTURE_PARENTS` in the core's `source_stamp` module.
pub(super) struct Directory {
    path: PathBuf,
    _exclusive: MutexGuard<'static, ()>,
}

impl Directory {
    pub(super) fn new() -> Self {
        static FIXTURES: Mutex<()> = Mutex::new(());
        let exclusive = FIXTURES.lock().unwrap_or_else(PoisonError::into_inner);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for parent in [
            "tmp/source-stamp-fixtures",
            "tmp/core-working-input-fixtures",
            "tmp/working-input-fixtures",
        ] {
            fs::create_dir_all(root.join(parent)).expect("a fixture parent");
        }
        let parent = root.join("tmp/working-input-fixtures");
        let path = parent.join(NodeId::mint().as_str());
        fs::create_dir(&path).expect("a new fixture directory");
        Self {
            path: path
                .canonicalize()
                .expect("the canonical fixture directory"),
            _exclusive: exclusive,
        }
    }

    pub(super) fn file(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.path.join(name);
        fs::write(&path, contents).expect("a fixture source");
        path
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(super) fn change(session: &mut Session, edit: Edit) -> Option<NodeId> {
    session
        .edit_graph(session.graph_revision(), &edit)
        .expect("the current graph revision")
        .expect("a valid graph edit")
}

pub(super) fn add(session: &mut Session, kind: Kind, follows: Option<&NodeId>) -> NodeId {
    change(
        session,
        Edit::Add {
            id: NodeId::mint(),
            kind,
            follows: follows.cloned(),
            name: None,
        },
    )
    .expect("the added node")
}

pub(super) fn one_step(entry: &str) -> dageist_editor::document::Document {
    dageist_editor::document::Document::read(
        &serde_json::json!({
            "version": 1,
            "steps": [{
                "id": "step",
                "call": { "entry": entry, "arguments": {} },
            }],
        })
        .to_string(),
        TimeZonePolicy::Validate,
    )
    .expect("a single-step document")
}

pub(super) fn set_steps(session: &mut Session, node: &NodeId, entry: &str) {
    let revision = session.document(node).expect("a transform").1;
    session
        .edit_document(node, revision, |_| {
            Ok::<_, std::convert::Infallible>(one_step(entry))
        })
        .expect("the current document revision")
        .expect("a valid document edit");
}

pub(super) struct Fixture {
    pub(super) workspace: Workspace,
    pub(super) target: NodeId,
    pub(super) ancestor: NodeId,
    pub(super) source: PathBuf,
    pub(super) files: Directory,
}

impl Fixture {
    fn new() -> Self {
        Self::with_workspace(|session, _| {
            Workspace::of(session, crate::test_support::fixture_engine().clone())
        })
    }

    pub(super) fn with_workspace(make: impl FnOnce(Session, &Path) -> Workspace) -> Self {
        let files = Directory::new();
        let source = files.file("source.csv", "value\n1\n2\n3\n");
        let mut session = Session::new(1);
        let node = add(&mut session, Kind::Source, None);
        change(
            &mut session,
            Edit::SetFile {
                node: node.clone(),
                file: Some(File {
                    path: source.to_str().expect("the source path").to_owned(),
                    format: Format::Csv,
                }),
            },
        );
        let ancestor = add(&mut session, Kind::Transform, Some(&node));
        let target = add(&mut session, Kind::Transform, Some(&ancestor));
        set_steps(&mut session, &ancestor, "LazyFrame.reverse");
        set_steps(&mut session, &target, "LazyFrame.reverse");
        Self {
            workspace: make(session, &source),
            target,
            ancestor,
            source,
            files,
        }
    }

    pub(super) fn request(&self) -> Request {
        let (snapshot, generation) = self.workspace.preparation_snapshot();
        Request::new(&snapshot, generation, &self.target)
    }

    pub(super) fn ready(&self) -> Option<Arc<dageist::PreparedInput>> {
        self.request().ready(self.workspace.preparations(), false)
    }

    /// Rows collected for the target as a foreground report collects them, not yet published.
    pub(super) fn seed(&self) -> Seed {
        let engine = self.workspace.engine();
        let (snapshot, generation) = self.workspace.preparation_snapshot();
        let attempt = self.workspace.preparations().current_attempt();
        let bindings =
            bindings_of(&snapshot, &self.target, engine).expect("the working input is bound");
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = EngineContext::<dyn GraphEngine>::new(engine, &request);
        Request::new(&snapshot, generation, &self.target)
            .seed(attempt, &bindings, context)
            .expect("the inputs were collected")
            .expect("the eligible source can seed the cache")
    }

    /// Publishes a seed, as a successful foreground read does.
    pub(super) fn publish(&self, seed: Seed) {
        if let Some(seed) = seed.revalidate() {
            seed.publish(self.workspace.preparations(), &self.workspace.lock());
        }
    }

    pub(super) fn assert_rows(&self, input: &dageist::PreparedInput, values: &[&str]) {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = self.workspace.engine_context(&request);
        let snapshot = self.workspace.snapshot();
        let document = snapshot.document(&self.target).expect("the target").0;
        let through = StepId::new("step").expect("the step id");
        let preview = input
            .preview(
                document,
                &Inputs::new(),
                &through,
                values.len() + 1,
                context,
            )
            .expect("a preview of the published rows");
        let rows: Vec<_> = values
            .iter()
            .map(|value| vec![Some((*value).to_owned())])
            .collect();
        assert_eq!(preview.rows(), rows.as_slice());
    }
}

#[test]
fn a_failed_foreground_report_leaves_its_seed_unpublished() {
    let fixture = Fixture::new();
    let engine = fixture.workspace.engine();
    let (snapshot, generation) = fixture.workspace.preparation_snapshot();
    let (document, revision) = snapshot.document(&fixture.target).expect("the target");
    let attempt = fixture.workspace.preparations().current_attempt();
    let bindings = bindings_of(&snapshot, &fixture.target, engine).expect("the input bindings");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::<dyn GraphEngine>::new(engine, &request);
    let seed = Request::new(&snapshot, generation, &fixture.target)
        .seed(attempt, &bindings, context)
        .expect("the inputs were collected")
        .expect("the eligible source can seed the cache");
    assert!(fixture.ready().is_none());

    request.cancel();
    assert!(
        seed.input()
            .run(document, &bindings.inputs, context)
            .is_err()
    );
    drop(seed);
    assert!(fixture.ready().is_none());

    let state = crate::document::document_state_view(&fixture.workspace, fixture.target.as_str())
        .expect("the document can be reported by a new request");
    assert_eq!(state.revision, revision);
    assert_eq!(
        state.graph_revision,
        fixture.workspace.snapshot().graph_revision()
    );
    let ready = fixture
        .ready()
        .expect("a successful read publishes its seed");
    fixture.assert_rows(&ready, &["1", "2", "3"]);
}

#[test]
fn an_accepted_edit_can_publish_its_foreground_seed() {
    let fixture = Fixture::new();
    let snapshot = fixture.workspace.snapshot();
    let (_, revision) = snapshot.document(&fixture.target).expect("the target");
    let edit = serde_json::from_value(serde_json::json!({
        "kind": "removeStep",
        "step": { "stepIndex": 0, "stepId": "step", "path": [] },
    }))
    .expect("the edit request");
    assert!(fixture.ready().is_none());

    let answer = crate::document::edit_view(
        &fixture.workspace,
        fixture.target.as_str(),
        revision,
        std::slice::from_ref(&edit),
    )
    .expect("the edit saved");
    let crate::document::EditAnswerView::Edited(state) = answer else {
        panic!("the edit should be accepted: {answer:?}");
    };
    assert_eq!(state.revision, revision + 1);
    assert_eq!(
        state.graph_revision,
        fixture.workspace.snapshot().graph_revision()
    );
    let json = serde_json::to_value(&state).expect("the state serializes");
    assert_eq!(json["graphRevision"], state.graph_revision);
    assert!(fixture.ready().is_some());
}
