//! A materialized working input for a transform with a single, supported source lineage.
//! The cache owner checks the key on reuse and after collecting, before publishing rows.

use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};

use dageist_editor::document::{Document, Report, RowsError, RunError, Start, reader_file};
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Call, EngineContext, EngineError, GraphEngine, Inputs, Preview, Root, StepId, Value,
    WorkingRows,
};
use dageist_graph::{Body, File, Node, NodeId, Reference};

use crate::source_stamp::{SourceIdentity, SourceVersion};
use crate::{Bindings, Session};

const MAX_ANCESTORS: usize = 32;

/// What gives the first rows of a lineage, which is a file.
#[derive(Clone, Debug, PartialEq)]
enum RowSource<'a> {
    /// The file of a Source node.
    Source(Cow<'a, File>),
    /// The reader of the start of a transform's query, and the path that it reads.
    Reader { call: Cow<'a, Call>, path: PathBuf },
}

impl RowSource<'_> {
    fn path(&self) -> &Path {
        match self {
            Self::Source(file) => Path::new(&file.path),
            Self::Reader { path, .. } => path,
        }
    }

    fn into_owned(self) -> RowSource<'static> {
        match self {
            Self::Source(file) => RowSource::Source(Cow::Owned(file.into_owned())),
            Self::Reader { call, path } => RowSource::Reader {
                call: Cow::Owned(call.into_owned()),
                path,
            },
        }
    }
}

/// An ancestor of a target, by its document without the writer, which changes no row, at the
/// revision of the last edit that changed more than the writer.
#[derive(Clone, Debug, PartialEq)]
struct Ancestor {
    node: NodeId,
    rows_revision: u64,
    rows_document: Document,
}

/// The checked dependencies of a target's working input. The target's own document is applied
/// to that input and can change without rebuilding it, but for its reader, which gives the input
/// where the target's query starts from one.
#[derive(Clone, Debug)]
pub(super) struct Key {
    target: NodeId,
    source: NodeId,
    rows: RowSource<'static>,
    version: SourceVersion,
    ancestors: Vec<Ancestor>,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target
            && self.source == other.source
            && self.rows == other.rows
            && self.ancestors == other.ancestors
            && self.version.identity() == other.version.identity()
    }
}

impl Key {
    /// Returns a key only for a lineage of supported transforms over a regular file, whose steps
    /// are each one `LazyFrame` method without `methods`.
    pub(super) fn read(session: &Session, target: &NodeId) -> Option<Self> {
        let lineage = Lineage::supported(session, target)?;
        let version = SourceVersion::observe(lineage.rows.path())?;
        Some(Self {
            target: target.clone(),
            source: lineage.source.clone(),
            rows: lineage.rows.into_owned(),
            version,
            ancestors: lineage
                .ancestors
                .into_iter()
                .map(|(node, revision, document)| Ancestor {
                    node: node.clone(),
                    rows_revision: revision,
                    rows_document: document.without_writer(),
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
            && self.rows == lineage.rows
            && self.ancestors.len() == lineage.ancestors.len()
            && self.ancestors.iter().zip(lineage.ancestors).all(
                |(before, (node, revision, document))| {
                    before.node == *node
                        && before.rows_revision == revision
                        && before.rows_document == document.without_writer()
                },
            )
    }

    pub(super) fn source_matches_publication(&self) -> bool {
        SourceVersion::observe(self.rows.path()).as_ref() == Some(&self.version)
    }

    #[cfg(all(test, any(unix, windows)))]
    pub(super) fn is_current(&self, session: &Session) -> bool {
        self.matches_session(session) && self.source_matches_publication()
    }

    /// Checks whether already-collected rows still match the file and the directory identities.
    /// Parent change times matter during collection, since a transient swap could affect the
    /// rows read, but once collected an unrelated change under a directory is harmless.
    pub(super) fn source_is_current(&self) -> bool {
        SourceIdentity::observe(self.rows.path()).as_ref() == Some(self.version.identity())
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

    #[cfg(all(test, any(unix, windows)))]
    fn depends_on(&self, node: &NodeId) -> bool {
        self.source == *node || self.ancestors.iter().any(|ancestor| ancestor.node == *node)
    }
}

#[derive(PartialEq)]
struct Lineage<'a> {
    source: &'a NodeId,
    rows: RowSource<'a>,
    ancestors: Vec<(&'a NodeId, u64, &'a Document)>,
}

impl<'a> Lineage<'a> {
    fn supported(session: &'a Session, target: &'a NodeId) -> Option<Self> {
        let lineage = Self::of(session, target)?;
        lineage
            .ancestors
            .iter()
            .all(|(_, _, document)| supports(document))
            .then_some(lineage)
    }

    /// The lineage of `target` from the node whose file its rows come from: a Source node, or a
    /// transform whose query starts from a reader, `target` itself among them. A transform whose
    /// query starts from an empty table reads no rows of a file, whatever is connected to it, so
    /// neither it nor a transform after it has a lineage.
    fn of(session: &'a Session, target: &'a NodeId) -> Option<Self> {
        let graph = session.graph();
        let mut node = target;
        let (mut document, _) = session.document(node)?;
        let mut ancestors = Vec::new();
        loop {
            let body = graph.node(node)?.body();
            match document.start() {
                Start::ConnectedTable => {}
                Start::Reader(reader) => {
                    // A reader reads no connected table and takes no connected input: beside a
                    // table it is refused, and prepared rows are run with no input.
                    if !matches!(body, Body::Transform { table: None, inputs } if inputs.is_empty())
                    {
                        return None;
                    }
                    let path = reader_file(reader.call(), session.folder()).ok()?;
                    return Some(Self {
                        source: node,
                        rows: RowSource::Reader {
                            call: Cow::Borrowed(reader.call()),
                            path,
                        },
                        ancestors,
                    });
                }
                Start::Empty => return None,
            }
            let upstream = table_of(body)?;
            if let Some(Body::Source { file: Some(file) }) = graph.node(upstream).map(Node::body) {
                return Some(Self {
                    source: upstream,
                    rows: RowSource::Source(Cow::Borrowed(file)),
                    ancestors,
                });
            }
            if ancestors.len() == MAX_ANCESTORS {
                return None;
            }
            let (read, revision) = session.query(upstream)?;
            document = read;
            ancestors.push((upstream, revision, document));
            node = upstream;
        }
    }
}

fn table_of(body: &Body) -> Option<&NodeId> {
    match body {
        Body::Transform {
            table: Some(Reference::Table { node }),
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
    let Root::Call(call) = expression.root() else {
        return false;
    };
    expression.methods().is_empty()
        && call.entry_id() == "polars.col"
        && call.arguments().len() == 1
        && matches!(call.argument("name"), Some(Value::Columns(names))
            if names.len() == 1 && ordinary_name(&names[0]))
}

/// The `LazyFrame` methods, each a step without `methods`, that the preparation path exercises.
fn supports(document: &Document) -> bool {
    document.steps().iter().all(|step| {
        if !step.methods().is_empty() {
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
                    && matches!(call.argument("by"), Some(Value::List(keys))
                        if !keys.is_empty() && keys.iter().all(simple_column))
            }
            _ => false,
        }
    })
}

/// The capped working rows shared by report execution and selected-step preview.
pub struct PreparedInput {
    working: WorkingRows,
    estimated_bytes: usize,
}

impl fmt::Debug for PreparedInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedInput")
            .field("estimated_bytes", &self.estimated_bytes)
            .finish_non_exhaustive()
    }
}

impl PreparedInput {
    /// Collects at most `row_limit` working rows of the bindings' `table`.
    pub(super) fn load(
        bindings: &Bindings,
        row_limit: usize,
        context: EngineContext<'_, dyn GraphEngine>,
    ) -> Result<Self, QueryError<EngineError>> {
        Ok(Self::load_until(bindings, row_limit, &|| false, context)?
            .expect("foreground collection cannot stop"))
    }

    /// Prepares rows if the work is still wanted at the engine's native collection boundary.
    pub(super) fn load_until(
        bindings: &Bindings,
        row_limit: usize,
        should_stop: &dyn Fn() -> bool,
        context: EngineContext<'_, dyn GraphEngine>,
    ) -> Result<Option<Self>, QueryError<EngineError>> {
        let Some(working) = context.engine.working_rows(
            context.request,
            &bindings.table,
            row_limit,
            should_stop,
        )?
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
    pub(super) const fn estimated_bytes(&self) -> usize {
        self.estimated_bytes
    }

    /// Runs `document` over the rows and reports each step.
    ///
    /// # Errors
    ///
    /// When the document cannot be run.
    pub fn run(
        &self,
        document: &Document,
        inputs: &Inputs,
        context: EngineContext<'_, dyn GraphEngine>,
    ) -> Result<Report, RunError> {
        document.run_on(inputs, &self.working, context)
    }

    /// The rows after `step`, at most `limit` of them.
    ///
    /// # Errors
    ///
    /// When the step cannot be previewed.
    pub fn preview(
        &self,
        document: &Document,
        inputs: &Inputs,
        step: &StepId,
        limit: usize,
        context: EngineContext<'_, dyn GraphEngine>,
    ) -> Result<Preview, RowsError> {
        document.preview(inputs, &self.working, step, limit, context)
    }
}

#[cfg(all(test, any(unix, windows)))]
pub(super) mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use dageist_editor::document::{Reader, Writer};
    use dageist_engine_contract::{Call, NamedArgument, RequestContext};
    use dageist_engine_contract::{FileFormat, GraphEngine, TimeZonePolicy};
    use dageist_graph::{Edit, Format, InputKind, InputName, Kind};

    use super::*;

    pub(in crate::preparations) struct Directory {
        path: PathBuf,
        _exclusive: MutexGuard<'static, ()>,
    }

    impl Directory {
        pub(in crate::preparations) fn new() -> Self {
            // Publication checks ancestor change times. Within this test process hold one
            // fixture at a time, under a parent that only this test binary uses, outside
            // the system temp directory. Another test binary, such as the host's, keeps its
            // own parent, because a lock held here cannot order two processes. Every
            // fixture parent is made first, as `make_fixture_parents` explains.
            static FIXTURES: Mutex<()> = Mutex::new(());
            let exclusive = FIXTURES.lock().unwrap_or_else(PoisonError::into_inner);
            let parent =
                crate::source_stamp::make_fixture_parents().join("tmp/core-working-input-fixtures");
            let path = parent.join(NodeId::mint().as_str());
            fs::create_dir(&path).expect("a new fixture directory");
            Self {
                path: path
                    .canonicalize()
                    .expect("the canonical fixture directory"),
                _exclusive: exclusive,
            }
        }

        pub(in crate::preparations) fn file(&self, name: &str, contents: &str) -> PathBuf {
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

    pub(in crate::preparations) fn change(session: &mut Session, edit: Edit) -> Option<NodeId> {
        session
            .edit_graph(session.graph_revision(), &edit)
            .expect("the current graph revision")
            .expect("a valid graph edit")
    }

    pub(in crate::preparations) fn add(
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
            TimeZonePolicy::Validate,
        )
        .expect("a single-step document")
    }

    fn set_start(session: &mut Session, node: &NodeId, start: Start) {
        let revision = session.document(node).expect("a transform").1;
        session
            .edit_document(node, revision, |document| {
                Ok::<_, std::convert::Infallible>(document.with_start(start).expect("a start"))
            })
            .expect("the current document revision")
            .expect("a valid document edit");
    }

    pub(in crate::preparations) fn set_steps(session: &mut Session, node: &NodeId, entry: &str) {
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

    /// Sets the writer of `path` in the query of `node`, or no writer for `None`.
    fn set_writer(session: &mut Session, node: &NodeId, path: Option<&str>) {
        let writer = path.map(|path| {
            Writer::new(
                StepId::new("sink_parquet").expect("an identifier"),
                Call::from_parts(
                    "LazyFrame.sink_parquet",
                    vec![NamedArgument::new("path", Value::Path(path.to_owned()))],
                ),
            )
            .expect("a writer")
        });
        let revision = session.document(node).expect("a transform").1;
        session
            .edit_document(node, revision, |document| document.with_writer(writer))
            .expect("the current document revision")
            .expect("a valid document edit");
    }

    #[test]
    fn an_edit_of_a_writer_alone_keeps_the_key_of_the_prepared_rows() {
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n2\n");
        let mut session = Session::new(1);
        let source = add_source(&mut session, &path);
        let ancestor = add(&mut session, Kind::Transform, Some(&source));
        let target = add(&mut session, Kind::Transform, Some(&ancestor));
        set_steps(&mut session, &ancestor, "LazyFrame.reverse");
        let key = Key::read(&session, &target).expect("a supported input");
        for node in [&ancestor, &target] {
            for path in [Some("/out.parquet"), Some("../refused.parquet"), None] {
                set_writer(&mut session, node, path);
                assert!(key.is_current(&session), "{path:?}");
                assert_eq!(Key::read(&session, &target).as_ref(), Some(&key));
            }
        }
        // A step of the ancestor beside the writer changes the key, and so does a save of the
        // steps as they were before.
        set_writer(&mut session, &ancestor, Some("/out.parquet"));
        set_steps(&mut session, &ancestor, "LazyFrame.head");
        assert!(!key.is_current(&session));
        set_steps(&mut session, &ancestor, "LazyFrame.reverse");
        assert!(!key.is_current(&session));
    }

    #[test]
    fn a_query_that_starts_empty_has_no_key_nor_has_a_transform_after_it() {
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n");
        let mut session = Session::new(1);
        let source = add_source(&mut session, &path);
        let ancestor = add(&mut session, Kind::Transform, Some(&source));
        let target = add(&mut session, Kind::Transform, Some(&ancestor));
        let connected = session.clone();
        let key = Key::read(&connected, &target).expect("a supported input");
        set_start(&mut session, &target, Start::Empty);
        // The table stays connected, and the query still reads none of its rows.
        assert!(Key::read(&session, &target).is_none());
        let mut session = connected;
        set_start(&mut session, &ancestor, Start::Empty);
        assert!(Key::read(&session, &target).is_none());
        assert!(!key.matches_session(&session));
    }

    /// The start of a reader of `path`, which is given `arguments` beside its source.
    fn reader_of(path: &str, arguments: Vec<NamedArgument>) -> Start {
        let mut given = vec![NamedArgument::new("source", Value::Path(path.to_owned()))];
        given.extend(arguments);
        let reader = Reader::new(
            StepId::new("scan_parquet").expect("an identifier"),
            Call::from_parts("polars.scan_parquet", given),
        )
        .expect("a reader");
        Start::Reader(reader)
    }

    /// A reader's node and a transform after it, in a session of the folder of `files`.
    fn after_a_reader(files: &Directory, start: Start) -> (Session, NodeId, NodeId) {
        let mut session = Session::new(1).in_folder(files.path.clone());
        let made = add(&mut session, Kind::Transform, None);
        set_start(&mut session, &made, start);
        let target = add(&mut session, Kind::Transform, Some(&made));
        (session, made, target)
    }

    #[test]
    fn the_key_of_a_query_after_a_reader_holds_its_call_its_path_and_its_file() {
        let files = Directory::new();
        let path = files.file("data.parquet", "one");
        files.file("other.parquet", "two");
        let (session, made, target) = after_a_reader(&files, reader_of("data.parquet", Vec::new()));
        // The reader's node is the target of its own query, and the start of the lineage of the
        // transform after it.
        let own = Key::read(&session, &made).expect("the reader's own query");
        let after = Key::read(&session, &target).expect("a transform after a reader");
        assert!(own.depends_on(&made) && after.depends_on(&made));
        assert!(!after.depends_on(&target));

        // A step of the target applies to the prepared rows and is no part of the key, but a step
        // of the reader's node is part of the key of the transform after it.
        let mut edited = session.clone();
        set_steps(&mut edited, &target, "LazyFrame.reverse");
        assert!(after.is_current(&edited));
        let revision = edited.document(&made).expect("a transform").1;
        edited
            .edit_document(&made, revision, |document| {
                let Start::Reader(reader) = document.start() else {
                    panic!("a reader");
                };
                Ok::<_, std::convert::Infallible>(
                    one_step("LazyFrame.reverse")
                        .with_start(Start::Reader(reader.clone()))
                        .expect("identifiers of their own"),
                )
            })
            .expect("the current document revision")
            .expect("a valid document edit");
        assert!(own.is_current(&edited));
        assert!(!after.is_current(&edited));

        // Each change of the reader changes both keys: its path, and an argument of it, also for
        // the reader's own query, whose document is no part of the key.
        let rows = vec![NamedArgument::new("n_rows", Value::Integer(1))];
        for start in [
            reader_of("other.parquet", Vec::new()),
            reader_of("data.parquet", rows),
        ] {
            let mut changed = session.clone();
            set_start(&mut changed, &made, start);
            assert!(!own.matches_session(&changed));
            assert!(!after.matches_session(&changed));
            assert!(Key::read(&changed, &made).is_some_and(|key| key != own));
            assert!(Key::read(&changed, &target).is_some_and(|key| key != after));
        }

        // A change of the file drops the rows, though the path and the call stay.
        fs::write(&path, "another").expect("the file is replaced");
        assert!(!own.source_is_current() && !after.source_is_current());
        assert!(Key::read(&session, &made).is_some_and(|key| key != own));
    }

    #[test]
    fn a_reader_whose_query_cannot_be_prepared_has_no_key() {
        let files = Directory::new();
        let path = files.file("data.parquet", "one");
        let absolute = path.to_str().expect("a UTF-8 path");
        // A reader reads no connected table, so a table connected beside it is refused.
        let mut session = Session::new(1).in_folder(files.path.clone());
        let source = add_source(&mut session, &files.file("source.csv", "value\n1\n"));
        let made = add(&mut session, Kind::Transform, Some(&source));
        set_start(&mut session, &made, reader_of(absolute, Vec::new()));
        assert!(Key::read(&session, &made).is_none());

        // A path that a rule refuses, an argument that a rule refuses and a path of no file.
        let negative = vec![NamedArgument::new("n_rows", Value::Integer(-1))];
        for start in [
            reader_of("../data.parquet", Vec::new()),
            reader_of(absolute, negative),
            reader_of("missing.parquet", Vec::new()),
        ] {
            let (session, made, target) = after_a_reader(&files, start);
            assert!(Key::read(&session, &made).is_none());
            assert!(Key::read(&session, &target).is_none());
        }

        // An empty start reads no file, so it has no rows to prepare.
        let (session, made, target) = after_a_reader(&files, Start::Empty);
        assert!(Key::read(&session, &made).is_none());
        assert!(Key::read(&session, &target).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_reader_of_a_file_reached_by_a_link_is_not_eligible_for_preparation() {
        use std::os::unix::fs::symlink;

        let files = Directory::new();
        files.file("data.parquet", "one");
        symlink(
            files.path.join("data.parquet"),
            files.path.join("alias.parquet"),
        )
        .expect("a file alias");
        let (session, made, _) = after_a_reader(&files, reader_of("data.parquet", Vec::new()));
        assert!(Key::read(&session, &made).is_some());
        let (session, made, _) = after_a_reader(&files, reader_of("alias.parquet", Vec::new()));
        assert!(Key::read(&session, &made).is_none());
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
        assert_ne!(before.version, after.version);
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

    #[cfg(unix)]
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

        let eligible = |path: &Path| {
            let mut session = Session::new(1);
            let source = add_source(&mut session, path);
            let target = add(&mut session, Kind::Transform, Some(&source));
            Key::read(&session, &target).is_some()
        };
        assert!(eligible(&source));
        assert!(!eligible(&alias));
        assert!(!eligible(&through_directory));
    }

    #[test]
    fn report_and_selected_step_preview_share_the_original_capped_rows() {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = EngineContext::<dyn GraphEngine>::new(
            crate::preparations::tests::fixture_engine().as_ref(),
            &request,
        );
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n2\n3\n");
        let bindings = Bindings {
            table_name: Some("source".to_owned()),
            table: context
                .engine
                .scan(context.request, &path, FileFormat::Csv)
                .expect("the fixture scan"),
            inputs: Inputs::new(),
        };
        let document = one_step("LazyFrame.reverse");
        let working = context
            .engine
            .working_rows(context.request, &bindings.table, 2, &|| false)
            .expect("working rows are read")
            .expect("two working rows");
        let expected = document
            .run_on(&bindings.inputs, &working, context)
            .expect("the independent report");
        let preparation_request = RequestContext::within(std::time::Duration::from_secs(60));
        let preparation = EngineContext::<dyn GraphEngine>::new(
            crate::preparations::tests::fixture_engine().as_ref(),
            &preparation_request,
        );
        let prepared = PreparedInput::load(&bindings, 2, preparation).expect("a prepared input");
        preparation_request.cancel();

        fs::remove_file(path).expect("remove the backing file after materialization");
        let report = prepared
            .run(&document, &bindings.inputs, context)
            .expect("a report over prepared rows");
        assert_eq!(format!("{report:?}"), format!("{expected:?}"));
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
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = EngineContext::<dyn GraphEngine>::new(
            crate::preparations::tests::fixture_engine().as_ref(),
            &request,
        );
        let files = Directory::new();
        let path = files.file("source.csv", "value\n1\n2\n3\n");
        let bindings = Bindings {
            table_name: Some("source".to_owned()),
            table: context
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
