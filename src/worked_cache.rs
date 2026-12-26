//! Retaining successful graph work for an open workspace.
//!
//! A result belongs to one node and one engine generation. A lookup finds a result when the key of
//! the node equals the key that made it. The key of a source holds its path, its format and the
//! identity of its file. The key of a transform holds its document without its writer. That
//! document holds the start and the steps of its query. The key also holds the path and the
//! identity of the file of its reader, and its inputs, which carry the identity of each source
//! file below it. A writer changes no row, so an edit of it alone keeps the result. A transform
//! whose query gives its table at its start has no connected table, so its result also parks the
//! frame it started from.
//!
//! The module `source_stamp` says what the identity of a file holds. A walk stages the results
//! that it made. The workspace publishes them after the host checks the snapshot and observes the
//! files again. A retired engine generation loses its staged results.
//!
//! The cache holds at most 96 results, 8 MiB of weight and two versions of each node.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use dageist_editor::document::{Document, Report, Start, reader_file};
use dageist_engine_contract::{
    ColumnDescription, EngineError, Frame, FrameCache, FrameCacheGeneration, FrameCaching,
    InputBinding, Inputs, ParkedFrame, Root, Scalar, Value,
};
use dageist_graph::{Body, Format, InputKind, InputName, NodeId, ParameterName, Reference};

use crate::source_stamp::{SourceIdentity, SourceVersion};
use crate::{Bindings, Session, Worked, Workings};

const ENTRIES: usize = 96;
const VERSIONS_PER_NODE: usize = 2;
const TOTAL_WEIGHT: usize = 8 * 1024 * 1024;
const ENTRY_WEIGHT: usize = 128 * 1024;
const DOCUMENT_STEPS: usize = 32;
const ARGUMENT_DEPTH: usize = 16;

/// Bounded worked results for one open workspace.
#[derive(Default)]
pub struct WorkedCache {
    identity: Arc<AtomicU64>,
    state: Mutex<CacheState>,
}

#[derive(Default)]
struct CacheState {
    newest_publication: u64,
    entries: VecDeque<Arc<Entry>>,
}

/// A walk's cache entries awaiting publication by the current workspace.
///
/// Keep this value outside the lifetime of a workspace lock. Publishing can
/// move old parked outputs into it for release when it is dropped.
#[derive(Default)]
pub struct WorkedCacheStage {
    scope: Option<(Arc<AtomicU64>, FrameCacheGeneration)>,
    observations: BTreeMap<PathBuf, Option<SourceIdentity>>,
    entries: Vec<Arc<Entry>>,
    discarded: Vec<Arc<Entry>>,
    files_current: bool,
    observation_order: Option<u64>,
}

impl WorkedCacheStage {
    /// Rechecks observed files. Call outside the workspace and engine locks.
    /// A changed observation prevents this stage from ever being published.
    #[must_use]
    pub fn revalidate_files(&mut self) -> bool {
        if !self.files_current && self.scope.is_some() {
            return false;
        }
        let Some((order, _)) = &self.scope else {
            return true;
        };
        // Reserve before reading any file. A delayed validation can miss
        // publication, but cannot displace a later accepted observation.
        self.observation_order = order
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
            .ok()
            .map(|previous| previous + 1);
        self.files_current &= self.observation_order.is_some()
            && self.observations.iter().all(|(path, before)| {
                before
                    .as_ref()
                    .is_none_or(|before| SourceIdentity::observe(path).as_ref() == Some(before))
            });
        self.files_current
    }
}

impl WorkedCache {
    /// Retains the staged results of a still-current snapshot or successful save.
    ///
    /// Revalidate files outside the workspace lock first. Call this while
    /// the workspace's publication fence still holds. A retired engine
    /// generation loses its staged entries.
    pub fn publish(&self, stage: &mut WorkedCacheStage, engine: &dyn FrameCaching) {
        let Some((identity, generation)) = stage.scope.take() else {
            return;
        };
        if !stage.files_current
            || !Arc::ptr_eq(&identity, &self.identity)
            || stage.entries.is_empty()
        {
            return;
        }
        if let Some(frames) = engine.frame_cache() {
            let _ = frames.with_current_generation(&generation, &mut || self.install(stage));
        }
    }

    fn install(&self, stage: &mut WorkedCacheStage) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(observation) = stage.observation_order else {
            return;
        };
        if observation <= state.newest_publication {
            return;
        }
        state.newest_publication = observation;
        let entries = &mut state.entries;
        let mut present: BTreeSet<_> = entries
            .iter()
            .map(|entry| entry.content.address())
            .collect();
        for new in stage.entries.drain(..) {
            if entries.iter().any(|entry| {
                entry.node == new.node && entry.generation == new.generation && entry.key == new.key
            }) || !new.key.predecessors_available(&present)
            {
                // An earlier publication may already have installed the same
                // result under a different predecessor identity.
                stage.discarded.push(new);
                continue;
            }
            let mut versions = entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.node == new.node);
            if let Some((oldest, _)) = versions.next()
                && versions.count() >= VERSIONS_PER_NODE - 1
            {
                let victim = entries
                    .remove(oldest)
                    .expect("the previous version is present");
                present.remove(&victim.content.address());
                stage.discarded.push(victim);
            }
            present.insert(new.content.address());
            entries.push_back(new);
        }
        let mut weight = entries.iter().map(|entry| entry.weight).sum::<usize>();
        while entries.len() > ENTRIES || weight > TOTAL_WEIGHT {
            let old = entries.pop_front().expect("an oversized cache is nonempty");
            weight -= old.weight;
            stage.discarded.push(old);
        }
        // A dependent was installed after its predecessors. Evictions can
        // remove the only route to a dependent, even when its own node is warm.
        let mut reachable = VecDeque::with_capacity(entries.len());
        present.clear();
        for entry in entries.drain(..) {
            if entry.key.predecessors_available(&present) {
                present.insert(entry.content.address());
                reachable.push_back(entry);
            } else {
                stage.discarded.push(entry);
            }
        }
        *entries = reachable;
    }

    fn find(
        &self,
        node: &NodeId,
        generation: &FrameCacheGeneration,
        key: &Key,
    ) -> Option<Arc<Entry>> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .iter()
            .rev()
            .find(|entry| {
                &entry.node == node && &entry.generation == generation && &entry.key == key
            })
            .cloned()
    }
}

pub(crate) struct CacheWalk<'a> {
    cache: &'a WorkedCache,
    frames: &'a dyn FrameCache,
    generation: FrameCacheGeneration,
    pub(crate) stage: WorkedCacheStage,
    predecessors: BTreeMap<NodeId, Arc<Entry>>,
    staged_weight: usize,
}

impl<'a> CacheWalk<'a> {
    pub(crate) fn new(cache: &'a WorkedCache, engine: &'a dyn FrameCaching) -> Option<Self> {
        let frames = engine.frame_cache()?;
        let generation = frames.current_generation()?;
        Some(Self {
            cache,
            frames,
            stage: WorkedCacheStage {
                scope: Some((Arc::clone(&cache.identity), generation.clone())),
                files_current: true,
                ..WorkedCacheStage::default()
            },
            generation,
            predecessors: BTreeMap::new(),
            staged_weight: 0,
        })
    }

    pub(crate) fn validate_generation(&self) -> Result<bool, EngineError> {
        self.frames
            .with_current_generation(&self.generation, &mut || {})
    }

    pub(crate) fn needs_validation(&self) -> bool {
        !self.predecessors.is_empty() || !self.stage.files_current
    }

    pub(crate) fn reject_read(&mut self) {
        self.stage.files_current = false;
    }

    /// Observes each contributing path immediately before this node can read it.
    pub(crate) fn observe_read(&self, key: &Key) -> Option<ReadVersions> {
        let mut pending = vec![key];
        let mut visited = BTreeSet::new();
        let mut paths = BTreeSet::new();
        while let Some(key) = pending.pop() {
            match key {
                Key::Source { path, .. } => {
                    paths.insert(path);
                }
                Key::Transform {
                    table,
                    reader,
                    named,
                    ..
                } => {
                    paths.extend(reader.as_ref().map(|reader| &reader.path));
                    let named_tables = named.iter().filter_map(|(_, input)| match input {
                        NamedDependency::Table(table) => Some(table),
                        NamedDependency::Parameter { .. } => None,
                    });
                    for table in table.iter().chain(named_tables) {
                        if visited.insert(&table.node) {
                            pending.push(&self.predecessors.get(&table.node)?.key);
                        }
                    }
                }
            }
        }
        let files = paths
            .into_iter()
            .map(|path| {
                let current = SourceVersion::observe(path)?;
                let expected = self.stage.observations.get(path)?.as_ref()?;
                (current.identity() == expected).then(|| (path.clone(), current))
            })
            .collect::<Option<_>>()?;
        Some(ReadVersions(files))
    }

    pub(crate) fn into_stage(self) -> WorkedCacheStage {
        if self.stage.entries.is_empty() {
            WorkedCacheStage::default()
        } else {
            self.stage
        }
    }

    pub(crate) fn key(&mut self, session: &Session, node: &NodeId) -> Option<(Key, usize)> {
        match session.graph().node(node)?.body() {
            Body::Source { file: Some(file) } => {
                let path = Path::new(&file.path);
                let observation = self.observed(path)?;
                let weight = 512 + file.path.len() + observation.depth() * 32;
                Some((
                    Key::Source {
                        path: path.to_owned(),
                        format: file.format,
                        file: observation.clone(),
                    },
                    weight,
                ))
            }
            Body::Transform { table, inputs } if inputs.len() <= 16 => {
                let (document, _) = session.document(node)?;
                if !cacheable(document) {
                    return None;
                }
                // A writer changes no row, so an edit of the writer alone keeps the work.
                let document = document.without_writer();
                let document_weight = debug_weight(&document, ENTRY_WEIGHT)?;
                let (table, reader, mut inherited) = match (document.start(), table) {
                    (Start::ConnectedTable, Some(table)) => {
                        let (table, weight) = self.dependency(session, table)?;
                        (Some(table), None, weight)
                    }
                    (Start::Empty, None) => (None, None, 0),
                    (Start::Reader(reader), None) => {
                        let path = reader_file(reader.call(), session.folder()).ok()?;
                        let file = self.observed(&path)?.clone();
                        let weight = path.as_os_str().len() + file.depth() * 32;
                        (None, Some(ReaderFile { path, file }), weight)
                    }
                    (Start::ConnectedTable, None) | (Start::Empty | Start::Reader(_), Some(_)) => {
                        return None;
                    }
                };
                let mut named = Vec::with_capacity(inputs.len());
                for (name, input) in inputs {
                    let (from, weight) =
                        self.named_dependency(session, input.kind, input.from.as_ref()?)?;
                    inherited = inherited
                        .saturating_add(weight)
                        .saturating_add(name.as_str().len());
                    named.push((name.clone(), from));
                }
                let weight = inherited
                    .saturating_add(document_weight)
                    .saturating_add(512);
                (weight <= ENTRY_WEIGHT).then_some((
                    Key::Transform {
                        document: Box::new(document),
                        table,
                        reader,
                        named,
                    },
                    weight,
                ))
            }
            _ => None,
        }
    }

    /// The identity of the file at `path`, observed once in this walk.
    fn observed(&mut self, path: &Path) -> Option<&SourceIdentity> {
        if self.stage.observations.len() >= ENTRIES && !self.stage.observations.contains_key(path) {
            return None;
        }
        self.stage
            .observations
            .entry(path.to_owned())
            .or_insert_with(|| SourceIdentity::observe(path))
            .as_ref()
    }

    fn dependency(&self, session: &Session, reference: &Reference) -> Option<(Dependency, usize)> {
        let Reference::Table { node } = reference else {
            return None;
        };
        let predecessor = self.predecessors.get(node)?;
        let name = session.graph().node(node)?.name().to_string();
        let charged = predecessor.weight.saturating_add(name.len());
        Some((
            Dependency {
                node: node.clone(),
                name,
                content: predecessor.content.clone(),
            },
            charged,
        ))
    }

    fn named_dependency(
        &self,
        session: &Session,
        kind: InputKind,
        reference: &Reference,
    ) -> Option<(NamedDependency, usize)> {
        match (kind, reference) {
            (InputKind::Table, Reference::Table { .. }) => self
                .dependency(session, reference)
                .map(|(dependency, weight)| (NamedDependency::Table(dependency), weight)),
            (InputKind::Value, Reference::Parameter { node, name }) => {
                let Body::Parameters { values } = session.graph().node(node)?.body() else {
                    return None;
                };
                let parameter = values.get(name)?;
                let weight = parameter.dtype.len().checked_add(parameter.value.len())?;
                (weight <= ENTRY_WEIGHT).then(|| {
                    (
                        NamedDependency::Parameter {
                            node: node.clone(),
                            name: name.clone(),
                            dtype: parameter.dtype.clone(),
                            value: parameter.value.clone(),
                        },
                        weight,
                    )
                })
            }
            _ => None,
        }
    }

    pub(crate) fn restore(&self, node: &NodeId, key: &Key) -> Option<(Arc<Entry>, CachedFrames)> {
        let entry = self.cache.find(node, &self.generation, key)?;
        let output = self.frames.restore_frame(&self.generation, &entry.output)?;
        let start = match &entry.start {
            Some(parked) => Some(self.frames.restore_frame(&self.generation, parked)?),
            None => None,
        };
        Some((entry, CachedFrames { output, start }))
    }

    pub(crate) fn use_entry(&mut self, node: &NodeId, entry: &Arc<Entry>) {
        self.predecessors.insert(node.clone(), Arc::clone(entry));
    }

    pub(crate) fn retain(&mut self, node: &NodeId, key: Key, weight: usize, worked: &Worked) {
        if !worked.problems.is_empty() || self.stage.entries.len() >= ENTRIES {
            return;
        }
        let (Some(output), Some(columns)) = (&worked.output, &worked.columns) else {
            return;
        };
        let mut parameters = BTreeMap::new();
        if let Key::Transform { named, .. } = &key {
            let Some(bindings) = &worked.bindings else {
                return;
            };
            for (name, dependency) in named {
                if matches!(dependency, NamedDependency::Parameter { .. }) {
                    let Some(InputBinding::Value(value)) = bindings.inputs.get(name.as_str())
                    else {
                        return;
                    };
                    parameters.insert(name.clone(), value.clone());
                }
            }
        }
        let Some(weight) = debug_weight(
            &(columns, &worked.report, &parameters),
            ENTRY_WEIGHT.saturating_sub(weight),
        )
        .map(|extra| weight + extra) else {
            return;
        };
        if self.staged_weight + weight > TOTAL_WEIGHT {
            return;
        }
        let Some(output) = self.frames.park_frame(&self.generation, output) else {
            return;
        };
        let start = match (&key, &worked.bindings) {
            (Key::Transform { table: None, .. }, Some(bindings)) => {
                let Some(parked) = self.frames.park_frame(&self.generation, &bindings.table) else {
                    return;
                };
                Some(parked)
            }
            _ => None,
        };
        let entry = Arc::new(Entry {
            node: node.clone(),
            key,
            weight,
            generation: self.generation.clone(),
            content: Content(Arc::new(())),
            output,
            start,
            columns: columns.clone(),
            report: worked
                .report
                .as_ref()
                .map(|report| report.with_output(None)),
            parameters,
        });
        self.use_entry(node, &entry);
        self.stage.entries.push(entry);
        self.staged_weight += weight;
    }
}

pub(crate) struct Entry {
    node: NodeId,
    key: Key,
    weight: usize,
    generation: FrameCacheGeneration,
    content: Content,
    output: ParkedFrame,
    /// The frame that a transform whose query gives its table at its start started from: an empty
    /// table, or the table of its reader.
    start: Option<ParkedFrame>,
    columns: Vec<ColumnDescription>,
    report: Option<Report>,
    parameters: BTreeMap<InputName, Scalar>,
}

/// The frames of a cached result, restored for the walk that found it.
pub(crate) struct CachedFrames {
    output: Frame,
    /// The frame of the start, for a transform whose query gives its table there.
    start: Option<Frame>,
}

impl Entry {
    pub(crate) fn restore(
        &self,
        key: &Key,
        frames: CachedFrames,
        workings: &Workings,
    ) -> Option<Worked> {
        let CachedFrames { output, start } = frames;
        let bindings = match key {
            Key::Source { .. } => None,
            Key::Transform { table, named, .. } => {
                let mut inputs = Inputs::new();
                for (name, dependency) in named {
                    match dependency {
                        NamedDependency::Table(dependency) => inputs.add_frame(
                            name.as_str(),
                            &dependency.name,
                            workings.frame(&dependency.node)?,
                        ),
                        NamedDependency::Parameter { .. } => {
                            inputs.add_parameter(name.as_str(), self.parameters.get(name)?.clone())
                        }
                    }
                    .ok()?;
                }
                let (table_name, table) = match table {
                    Some(table) => (
                        Some(table.name.clone()),
                        workings.frame(&table.node)?.clone(),
                    ),
                    None => (None, start?),
                };
                Some(Bindings {
                    table_name,
                    table,
                    inputs,
                })
            }
        };
        Some(Worked {
            columns: Some(self.columns.clone()),
            problems: Vec::new(),
            bindings,
            report: self
                .report
                .as_ref()
                .map(|report| report.with_output(Some(output.clone()))),
            output: Some(output),
        })
    }
}

#[derive(Clone)]
struct Content(Arc<()>);

impl Content {
    fn address(&self) -> usize {
        Arc::as_ptr(&self.0).addr()
    }
}

impl PartialEq for Content {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(PartialEq)]
pub(crate) enum Key {
    Source {
        path: PathBuf,
        format: Format,
        file: SourceIdentity,
    },
    Transform {
        /// The document without its writer.
        document: Box<Document>,
        /// The connected table, and `None` where the query gives its table at its start.
        table: Option<Dependency>,
        /// The file of the reader, where the query starts from one.
        reader: Option<ReaderFile>,
        named: Vec<(InputName, NamedDependency)>,
    },
}

impl Key {
    fn predecessors_available(&self, present: &BTreeSet<usize>) -> bool {
        let Self::Transform { table, named, .. } = self else {
            return true;
        };
        table
            .as_ref()
            .is_none_or(|table| present.contains(&table.content.address()))
            && named.iter().all(|(_, dependency)| match dependency {
                NamedDependency::Table(dependency) => {
                    present.contains(&dependency.content.address())
                }
                NamedDependency::Parameter { .. } => true,
            })
    }
}

/// The file that a transform's reader reads.
#[derive(PartialEq)]
pub(crate) struct ReaderFile {
    path: PathBuf,
    file: SourceIdentity,
}

#[derive(PartialEq)]
pub(crate) struct Dependency {
    node: NodeId,
    name: String,
    content: Content,
}

#[derive(PartialEq)]
pub(crate) enum NamedDependency {
    Table(Dependency),
    Parameter {
        node: NodeId,
        name: ParameterName,
        dtype: String,
        value: String,
    },
}

/// Whether the work of `document` can be kept, which its steps decide. The key holds what each
/// start reads: the connected table, or a reader and the identity of its file.
fn cacheable(document: &Document) -> bool {
    document.steps().len() <= DOCUMENT_STEPS
        && document.steps().iter().all(|step| {
            step.calls().all(|call| {
                matches!(
                    call.entry_id(),
                    "LazyFrame.drop_nulls"
                        | "LazyFrame.filter"
                        | "LazyFrame.head"
                        | "LazyFrame.join"
                        | "LazyFrame.reverse"
                        | "LazyFrame.select"
                        | "LazyFrame.sort"
                        | "LazyFrame.tail"
                        | "LazyFrame.with_columns"
                ) && call
                    .arguments()
                    .iter()
                    .all(|given| cacheable_value(given.value(), ARGUMENT_DEPTH))
            })
        })
}

fn cacheable_value(value: &Value, depth: usize) -> bool {
    let Some(depth) = depth.checked_sub(1) else {
        return false;
    };
    match value {
        Value::Expression(expression) => {
            let table = match expression.root() {
                Root::Call(table) => Some(table),
                Root::Input(_) => None,
                Root::Hole => return false,
            };
            table.into_iter().chain(expression.methods()).all(|call| {
                matches!(
                    call.entry_id(),
                    "polars.col"
                        | "polars.lit"
                        | "Expr.add"
                        | "Expr.eq"
                        | "Expr.ge"
                        | "Expr.gt"
                        | "Expr.le"
                        | "Expr.lt"
                        | "Expr.mul"
                        | "Expr.ne"
                        | "Expr.sub"
                ) && call
                    .arguments()
                    .iter()
                    .all(|given| cacheable_value(given.value(), depth))
            })
        }
        Value::Pairs(pairs) => pairs
            .iter()
            .all(|(key, value)| cacheable_value(key, depth) && cacheable_value(value, depth)),
        Value::List(values) => values.iter().all(|value| cacheable_value(value, depth)),
        Value::Float(_) | Value::Path(_) => false,
        _ => true,
    }
}

fn debug_weight(value: &impl fmt::Debug, bound: usize) -> Option<usize> {
    struct Weight {
        bound: usize,
        bytes: usize,
    }
    impl fmt::Write for Weight {
        fn write_str(&mut self, string: &str) -> fmt::Result {
            self.bytes = self.bytes.saturating_add(string.len());
            if self.bytes > self.bound {
                Err(fmt::Error)
            } else {
                Ok(())
            }
        }
    }
    let mut weight = Weight { bound, bytes: 0 };
    write!(weight, "{value:?}").ok()?;
    Some(weight.bytes)
}

/// Versions are strict during a native read. Once the read is complete, later
/// reuse and publication compare file and directory identities instead.
pub(crate) struct ReadVersions(Vec<(PathBuf, SourceVersion)>);

impl ReadVersions {
    pub(crate) fn is_current(&self) -> bool {
        self.0
            .iter()
            .all(|(path, before)| SourceVersion::observe(path).as_ref() == Some(before))
    }
}
