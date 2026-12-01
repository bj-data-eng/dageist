//! A materialized working input for a transform with a single, supported source lineage.
//! The cache owner checks the key on reuse and after collecting, before publishing rows.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use dageist::{Bindings, Session};
use dageist_editor::document::{Document, RowsError, RunError};
use dageist_engine_contract::WorkingRows;
use dageist_engine_contract::{EngineContext, Inputs, Preview, Start, StepId, Value};
use dageist_graph::{Body, File, NodeId, Reference};

use crate::report::RunView;
use crate::sample_table::ErrorView;

const MAX_ANCESTORS: usize = 32;

/// An observed version of a regular file and the directories that resolve its path. Directory
/// change times let a swap invalidate the version after the original leaf has returned. Each
/// check reads one stamp per component, without listing directories or reading the file. It
/// observes versions at the checks and does not lock the path against a later change.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SourceVersion {
    canonical: PathBuf,
    identity: FileIdentity,
    parents: Vec<MetadataVersion>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileIdentity {
    version: MetadataVersion,
    bytes: u64,
    modified: SystemTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MetadataVersion {
    device: u64,
    inode: u64,
    changed: (i64, i64),
}

impl SourceVersion {
    fn same_input(&self, other: &Self) -> bool {
        self.canonical == other.canonical
            && self.identity == other.identity
            && self
                .parents
                .iter()
                .map(|parent| (parent.device, parent.inode))
                .eq(other
                    .parents
                    .iter()
                    .map(|parent| (parent.device, parent.inode)))
    }

    #[cfg(unix)]
    fn read(path: &str) -> Option<Self> {
        // A scan pattern or a remote location can refer to inputs other than the file stat sees.
        if path.contains("://") || path.contains(['*', '?', '[', ']', '{', '}']) {
            return None;
        }
        let path = Path::new(path);
        let canonical = path.canonicalize().ok()?;
        // The scan uses the configured path. An alias can be retargeted during collection and
        // restored before the next check, so only prepare from the canonical component path.
        if path != canonical.as_path() {
            return None;
        }
        let identity = FileIdentity::read(path)?;
        let parents = canonical
            .ancestors()
            .skip(1)
            .map(|directory| {
                let facts = std::fs::symlink_metadata(directory)
                    .ok()
                    .filter(std::fs::Metadata::is_dir)?;
                MetadataVersion::of(&facts)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            canonical,
            identity,
            parents,
        })
    }

    #[cfg(not(unix))]
    fn read(_: &str) -> Option<Self> {
        // This host has no equivalent change-time and file-identity check on these platforms.
        None
    }
}

#[cfg(unix)]
impl FileIdentity {
    fn read(path: &Path) -> Option<Self> {
        let facts = std::fs::symlink_metadata(path).ok()?;
        if !facts.is_file() {
            return None;
        }
        Some(Self {
            version: MetadataVersion::of(&facts)?,
            bytes: facts.len(),
            modified: facts.modified().ok()?,
        })
    }
}

#[cfg(unix)]
impl MetadataVersion {
    fn of(facts: &std::fs::Metadata) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;

        let changed = (facts.ctime(), facts.ctime_nsec());
        if facts.ino() == 0 || changed == (0, 0) {
            return None;
        }
        Some(Self {
            device: facts.dev(),
            inode: facts.ino(),
            changed,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Ancestor {
    node: NodeId,
    revision: u64,
    document: Document,
}

/// The checked dependencies of a target's working input. The target's own document is applied
/// to that input and can change without rebuilding it.
#[derive(Clone, Debug)]
pub(crate) struct Key {
    target: NodeId,
    source: NodeId,
    file: File,
    version: SourceVersion,
    ancestors: Vec<Ancestor>,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target
            && self.source == other.source
            && self.file == other.file
            && self.ancestors == other.ancestors
            && self.version.same_input(&other.version)
    }
}

impl Key {
    /// Returns a key only for a start-only chain of supported transforms over a regular file.
    pub(crate) fn read(session: &Session, target: &NodeId) -> Option<Self> {
        let lineage = Lineage::supported(session, target)?;
        let version = SourceVersion::read(&lineage.file.path)?;
        Some(Self {
            target: target.clone(),
            source: lineage.source.clone(),
            file: lineage.file.clone(),
            version,
            ancestors: lineage
                .ancestors
                .into_iter()
                .map(|(node, revision, document)| Ancestor {
                    node: node.clone(),
                    revision,
                    document: document.clone(),
                })
                .collect(),
        })
    }

    /// Checks the ordered lineage and the full source observation before publishing new rows.
    pub(super) fn matches_session(&self, session: &Session) -> bool {
        let Some(lineage) = Lineage::of(session, &self.target) else {
            return false;
        };
        self.source == *lineage.source
            && self.file == *lineage.file
            && self.ancestors.len() == lineage.ancestors.len()
            && self.ancestors.iter().zip(lineage.ancestors).all(
                |(before, (node, revision, document))| {
                    before.node == *node
                        && before.revision == revision
                        && before.document == *document
                },
            )
    }

    pub(super) fn source_matches_publication(&self) -> bool {
        SourceVersion::read(&self.file.path).as_ref() == Some(&self.version)
    }

    #[cfg(test)]
    pub(crate) fn is_current(&self, session: &Session) -> bool {
        self.matches_session(session) && self.source_matches_publication()
    }

    /// Checks whether already-collected rows still match the file and the directory identities.
    /// Parent change times matter during collection, since a transient swap could affect the
    /// rows read, but once collected an unrelated change under a directory is harmless.
    pub(crate) fn source_is_current(&self) -> bool {
        SourceVersion::read(&self.file.path)
            .is_some_and(|current| self.version.same_input(&current))
    }

    /// Whether a saved document edit changes a target's possible working input.
    pub(super) fn affected_by_edit(session: &Session, target: &NodeId, edited: &NodeId) -> bool {
        Lineage::supported(session, target).is_none_or(|lineage| {
            lineage.source == edited || lineage.ancestors.iter().any(|(node, _, _)| *node == edited)
        })
    }

    /// Whether a saved graph edit changes the lineage of a target's possible working input.
    pub(super) fn affected_by_graph(prior: &Session, live: &Session, target: &NodeId) -> bool {
        Lineage::supported(prior, target) != Lineage::supported(live, target)
    }

    #[cfg(test)]
    fn depends_on(&self, node: &NodeId) -> bool {
        self.source == *node || self.ancestors.iter().any(|ancestor| ancestor.node == *node)
    }
}

#[derive(PartialEq)]
struct Lineage<'a> {
    source: &'a NodeId,
    file: &'a File,
    ancestors: Vec<(&'a NodeId, u64, &'a Document)>,
}

impl<'a> Lineage<'a> {
    fn supported(session: &'a Session, target: &NodeId) -> Option<Self> {
        let lineage = Self::of(session, target)?;
        lineage
            .ancestors
            .iter()
            .all(|(_, _, document)| supports(document))
            .then_some(lineage)
    }

    fn of(session: &'a Session, target: &NodeId) -> Option<Self> {
        session.document(target)?;
        let graph = session.graph();
        let mut node = start_of(graph.node(target)?.body())?;
        let mut ancestors = Vec::new();
        loop {
            let body = graph.node(node)?.body();
            if let Body::Source { file: Some(file) } = body {
                return Some(Self {
                    source: node,
                    file,
                    ancestors,
                });
            }
            if ancestors.len() == MAX_ANCESTORS {
                return None;
            }
            let upstream = start_of(body)?;
            let (document, revision) = session.document(node)?;
            ancestors.push((node, revision, document));
            node = upstream;
        }
    }
}

fn start_of(body: &Body) -> Option<&NodeId> {
    match body {
        Body::Transform {
            start: Some(Reference::Table { node }),
            inputs,
        } if inputs.is_empty() => Some(node),
        _ => None,
    }
}

fn ordinary_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('*') && !name.starts_with('^') && !name.ends_with('$')
}

fn simple_column(value: &Value) -> bool {
    let Value::Expression(expression) = value else {
        return false;
    };
    let Start::Call(call) = expression.start() else {
        return false;
    };
    expression.links().is_empty()
        && call.entry_id() == "polars.col"
        && call.arguments().len() == 1
        && matches!(call.argument("name"), Some(Value::Columns(names))
            if names.len() == 1 && ordinary_name(&names[0]))
}

/// The start-only operations exercised by the preparation path.
fn supports(document: &Document) -> bool {
    document.steps().iter().all(|step| {
        if !step.links().is_empty() {
            return false;
        }
        let call = step.call();
        match call.entry_id() {
            "LazyFrame.head" | "LazyFrame.tail" => {
                call.arguments().is_empty()
                    || (call.arguments().len() == 1
                        && matches!(call.argument("n"), Some(Value::Integer(n)) if *n >= 0))
            }
            "LazyFrame.reverse" => call.arguments().is_empty(),
            "LazyFrame.with_row_index" => {
                call.arguments().is_empty()
                    || (call.arguments().len() == 1
                        && matches!(call.argument("name"), Some(Value::String(name))
                            if ordinary_name(name)))
            }
            "LazyFrame.drop_nulls" => {
                call.arguments().is_empty()
                    || (call.arguments().len() == 1
                        && matches!(call.argument("subset"), Some(Value::Columns(names))
                            if !names.is_empty() && names.iter().all(|name| ordinary_name(name))))
            }
            "LazyFrame.sort" => {
                call.arguments().len() == 1
                    && matches!(call.argument("by"), Some(Value::Many(keys))
                        if !keys.is_empty() && keys.iter().all(simple_column))
            }
            _ => false,
        }
    })
}

/// The capped working rows shared by report execution and selected-step preview.
pub(crate) struct PreparedInput {
    working: WorkingRows,
    estimated_bytes: usize,
}

impl PreparedInput {
    pub(crate) fn load(
        bindings: &Bindings,
        row_limit: usize,
        context: EngineContext<'_>,
    ) -> Result<Self, ErrorView> {
        Ok(Self::load_until(bindings, row_limit, &|| false, context)?
            .expect("foreground collection cannot stop"))
    }

    /// Prepares rows if the work is still wanted at the engine's native collection boundary.
    pub(crate) fn load_until(
        bindings: &Bindings,
        row_limit: usize,
        should_stop: &dyn Fn() -> bool,
        context: EngineContext<'_>,
    ) -> Result<Option<Self>, ErrorView> {
        let Some(working) = context
            .engine
            .working_rows(context.request, &bindings.start, row_limit, should_stop)
            .map_err(ErrorView::from)?
        else {
            return Ok(None);
        };
        let estimated_bytes = working.estimated_bytes();
        Ok(Some(Self {
            working,
            estimated_bytes,
        }))
    }

    /// Polars' estimate of visible row buffers, which can share a larger allocation.
    pub(crate) const fn estimated_bytes(&self) -> usize {
        self.estimated_bytes
    }

    pub(crate) fn run(
        &self,
        document: &Document,
        inputs: &Inputs,
        context: EngineContext<'_>,
    ) -> Result<RunView, RunError> {
        let report = document.run_on(inputs, &self.working, context)?;
        Ok(RunView::of_report(&report))
    }

    pub(crate) fn preview(
        &self,
        document: &Document,
        inputs: &Inputs,
        step: &StepId,
        limit: usize,
        context: EngineContext<'_>,
    ) -> Result<Preview, RowsError> {
        document.preview(inputs, &self.working, step, limit, context)
    }
}

#[cfg(all(test, unix))]
pub(in crate::document) mod tests {
    mod counted;

    use std::fs;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use dageist_engine_contract::FileFormat;
    use dageist_engine_contract::RequestContext;
    use dageist_graph::{Edit, Format, InputKind, InputName, Kind};

    use super::*;

    pub(in crate::document) struct Directory {
        path: PathBuf,
        _exclusive: MutexGuard<'static, ()>,
    }

    impl Directory {
        pub(in crate::document) fn new() -> Self {
            // Publication checks ancestor change times. Hold one fixture at a time under
            // a parent outside the system temp directory used by other host tests.
            static FIXTURES: Mutex<()> = Mutex::new(());
            let exclusive = FIXTURES.lock().unwrap_or_else(PoisonError::into_inner);
            let parent =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/working-input-fixtures");
            fs::create_dir_all(&parent).expect("the working-input fixture parent");
            let path = parent.join(NodeId::mint().as_str());
            fs::create_dir(&path).expect("a new fixture directory");
            Self {
                path: path
                    .canonicalize()
                    .expect("the canonical fixture directory"),
                _exclusive: exclusive,
            }
        }

        pub(in crate::document) fn file(&self, name: &str, contents: &str) -> PathBuf {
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

    pub(in crate::document) fn change(session: &mut Session, edit: Edit) -> Option<NodeId> {
        session
            .edit_graph(session.graph_revision(), &edit)
            .expect("the current graph revision")
            .expect("a valid graph edit")
    }

    pub(in crate::document) fn add(
        session: &mut Session,
        kind: Kind,
        follows: Option<&NodeId>,
    ) -> NodeId {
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

    fn add_source(session: &mut Session, path: &Path) -> NodeId {
        let node = add(session, Kind::Source, None);
        change(
            session,
            Edit::SetFile {
                node: node.clone(),
                file: Some(File {
                    path: path.to_str().expect("fixture path").to_owned(),
                    format: Format::Csv,
                }),
            },
        );
        node
    }

    fn one_step(entry: &str) -> Document {
        Document::read(
            &serde_json::json!({
                "version": 1,
                "steps": [{
                    "id": "step",
                    "call": { "entry": entry, "arguments": {} },
                }],
            })
            .to_string(),
        )
        .expect("a single-step document")
    }

    pub(in crate::document) fn set_steps(session: &mut Session, node: &NodeId, entry: &str) {
        let revision = session.document(node).expect("a transform").1;
        session
            .edit_document(node, revision, |_| {
                Ok::<_, std::convert::Infallible>(one_step(entry))
            })
            .expect("the current document revision")
            .expect("a valid document edit");
    }

    #[test]
    fn key_tracks_upstream_identity_and_contents_without_keying_on_the_target_document() {
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n2\n3\n");
        let mut session = Session::new(1);
        let source = add_source(&mut session, &path);
        let ancestor = add(&mut session, Kind::Transform, Some(&source));
        let target = add(&mut session, Kind::Transform, Some(&ancestor));
        let mut other_document = session.clone();
        set_steps(&mut session, &ancestor, "LazyFrame.reverse");
        let key = Key::read(&session, &target).expect("a supported input");
        assert!(key.depends_on(&source));
        assert!(key.depends_on(&ancestor));
        assert!(!key.depends_on(&target));

        set_steps(&mut session, &target, "LazyFrame.reverse");
        assert!(key.is_current(&session));
        set_steps(&mut other_document, &ancestor, "LazyFrame.head");
        assert!(!key.is_current(&other_document));
        set_steps(&mut other_document, &ancestor, "LazyFrame.select");
        assert!(Key::read(&other_document, &target).is_none());

        change(
            &mut session,
            Edit::AddInput {
                node: target.clone(),
                name: InputName::new("secondary").expect("a valid input name"),
                kind: InputKind::Table,
            },
        );
        assert!(!key.is_current(&session));
        assert!(Key::read(&session, &target).is_none());
    }

    #[test]
    fn an_atomic_replacement_at_the_same_path_invalidates_its_file_version() {
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n");
        let path_word = path.to_str().expect("fixture path");
        let before = SourceVersion::read(path_word).expect("a regular file version");
        let replacement = files.file("replacement.csv", "value\n2\n");
        fs::OpenOptions::new()
            .write(true)
            .open(&replacement)
            .expect("open the replacement")
            .set_times(fs::FileTimes::new().set_modified(before.identity.modified))
            .expect("hold the modification time fixed");
        fs::rename(replacement, &path).expect("replace the source at the same path");
        let after = SourceVersion::read(path_word).expect("a replacement file version");
        assert_eq!(before.canonical, after.canonical);
        assert_eq!(before.identity.bytes, after.identity.bytes);
        assert_eq!(before.identity.modified, after.identity.modified);
        assert_ne!(before, after);
    }

    #[test]
    fn a_restored_parent_allows_ready_reuse_but_invalidates_an_in_flight_result() {
        let files = Directory::new();
        let parent = files.path.join("parent");
        let replacement = files.path.join("replacement");
        let held = files.path.join("held");
        fs::create_dir(&parent).expect("the original parent");
        fs::create_dir(&replacement).expect("the replacement parent");
        let leaf = parent.join("source.csv");
        fs::write(&leaf, "value\n1\n").expect("the original file");
        fs::write(replacement.join("source.csv"), "value\n2\n").expect("the replacement file");
        let mut session = Session::new(1);
        let source = add_source(&mut session, &leaf);
        let target = add(&mut session, Kind::Transform, Some(&source));
        let before = Key::read(&session, &target).expect("the original key");

        fs::rename(&parent, &held).expect("hold the original directory");
        fs::rename(&replacement, &parent).expect("substitute the fresh directory");
        assert!(!before.source_is_current());
        fs::rename(&parent, &replacement).expect("remove the substituted directory");
        fs::rename(&held, &parent).expect("restore the original directory");

        let after = Key::read(&session, &target).expect("the restored key");
        assert_eq!(before, after);
        assert_ne!(before.version.parents, after.version.parents);
        assert!(before.source_is_current());
        assert!(!before.is_current(&session));
    }

    #[test]
    fn adding_an_unrelated_sibling_keeps_the_ready_key_reusable() {
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n");
        let mut session = Session::new(1);
        let source = add_source(&mut session, &path);
        let target = add(&mut session, Kind::Transform, Some(&source));
        let before = Key::read(&session, &target).expect("the original key");

        files.file("unrelated.csv", "unrelated\n");

        let after = Key::read(&session, &target).expect("the current key");
        assert_eq!(before, after);
        assert!(before.source_is_current());
    }

    #[test]
    fn a_source_reached_by_a_symlink_is_not_eligible_for_preparation() {
        use std::os::unix::fs::symlink;

        let files = Directory::new();
        let source = files.file("source.csv", "value\n1\n");
        let alias = files.path.join("alias.csv");
        symlink(&source, &alias).expect("a file alias");
        let directory_alias = files.path.join("directory-alias");
        symlink(&files.path, &directory_alias).expect("a directory alias");
        let through_directory = directory_alias.join("source.csv");

        assert!(SourceVersion::read(source.to_str().expect("source path")).is_some());
        assert!(SourceVersion::read(alias.to_str().expect("file alias path")).is_none());
        assert!(
            SourceVersion::read(through_directory.to_str().expect("directory alias path"))
                .is_none()
        );
    }

    #[test]
    fn report_and_selected_step_preview_share_the_original_capped_rows() {
        let request = RequestContext::local();
        let context = EngineContext::new(crate::test_support::fixture_engine().as_ref(), &request);
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n2\n3\n");
        let bindings = Bindings {
            start_name: "source".to_owned(),
            start: context
                .engine
                .scan(context.request, &path, FileFormat::Csv)
                .expect("the fixture scan"),
            inputs: Inputs::new(),
        };
        let document = one_step("LazyFrame.reverse");
        let working = context
            .engine
            .working_rows(context.request, &bindings.start, 2, &|| false)
            .expect("working rows are read")
            .expect("two working rows");
        let expected = document
            .run_on(&bindings.inputs, &working, context)
            .expect("the independent report");
        let preparation_request = RequestContext::local();
        let preparation = EngineContext::new(
            crate::test_support::fixture_engine().as_ref(),
            &preparation_request,
        );
        let prepared = PreparedInput::load(&bindings, 2, preparation).expect("a prepared input");
        preparation_request.cancel();

        fs::remove_file(path).expect("remove the backing file after materialization");
        assert_eq!(
            prepared
                .run(&document, &bindings.inputs, context)
                .expect("a report over prepared rows"),
            RunView::of_report(&expected),
        );
        let step = StepId::new("step").expect("a step id");
        let preview = prepared
            .preview(&document, &bindings.inputs, &step, 10, context)
            .expect("the selected step's preview");
        assert_eq!(
            preview.rows(),
            &[vec![Some("2".to_owned())], vec![Some("1".to_owned())]]
        );
        request.cancel();
        let error = prepared
            .preview(&document, &bindings.inputs, &step, 10, context)
            .expect_err("the caller's cancelled request fails");
        assert!(matches!(error, RowsError::Engine(error) if error.is_cancelled()));
    }

    #[test]
    fn stopped_preparation_skips_collection_of_its_unreadable_source() {
        let request = RequestContext::local();
        let context = EngineContext::new(crate::test_support::fixture_engine().as_ref(), &request);
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n2\n3\n");
        let bindings = Bindings {
            start_name: "source".to_owned(),
            start: context
                .engine
                .scan(context.request, &path, FileFormat::Csv)
                .expect("the fixture scan"),
            inputs: Inputs::new(),
        };
        fs::remove_file(path).expect("remove the source before collection");

        let checked = std::cell::Cell::new(false);
        let prepared = PreparedInput::load_until(
            &bindings,
            2,
            &|| {
                checked.set(true);
                true
            },
            context,
        )
        .expect("the stop check precedes the failing collection");
        assert!(checked.get());
        assert!(prepared.is_none());
        assert!(PreparedInput::load(&bindings, 2, context).is_err());
    }
}
