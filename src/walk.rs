//! Working out the graph: each node in order, from the tables and values the
//! nodes before it give, without reading rows.
//!
//! A source scans its file and reads the file's schema. A Parameters node
//! reads each of its values as its dtype. A transform binds the table its
//! steps start from and each of its named inputs to what feeds them, and its
//! steps are run as a plan, which gives the table it gives. An output takes
//! the columns of the table it would write. What stops a node is reported on
//! it as a [`Problem`], and the nodes that read it report that it gives
//! nothing. An engine failure ends the entire attempt.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use dageist_editor::document::{Report, RunError};
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{ColumnDescription, Engine, EngineContext, Frame, Inputs};
use dageist_engine_contract::{EngineError, FileFormat};
use dageist_graph::{Body, Format, Gap, InputName, NodeId, ParameterName, Reference, Slot};

use crate::session::Session;
use crate::worked_cache::{CacheWalk, WorkedCache, WorkedCacheStage};

/// Something that keeps a node from being worked out, or that it would do
/// wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The node lacks a connection or a file.
    Gap(Gap),
    /// A source's file could not be read; the text says why.
    FileUnreadable(String),
    /// A value of a Parameters node is not a value of its dtype.
    ParameterUnreadable {
        /// The value.
        name: ParameterName,
        /// Why.
        reason: String,
    },
    /// A slot reads a node that gives nothing, because of its own problems.
    NothingGiven {
        /// The slot.
        slot: Slot,
        /// The node read.
        from: NodeId,
    },
    /// A slot reads a column the table it names does not have.
    NoSuchColumn {
        /// The slot.
        slot: Slot,
        /// The column.
        column: String,
    },
    /// A slot's input could not be connected; the text says why.
    InputUnreadable {
        /// The slot.
        slot: Slot,
        /// Why.
        reason: String,
    },
    /// A step of the transform is refused or still to be completed, so the
    /// transform gives no table. Its steps' report says which and why.
    StepsStopped,
    /// The transform's table could not be planned; the text says why.
    RunFailed(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let slot = |slot: &Slot| match slot {
            Slot::Start => "the table the steps start from".to_owned(),
            Slot::Input(name) => format!("the input {name}"),
            Slot::Written => "the table written".to_owned(),
        };
        match self {
            Self::Gap(Gap::Unconnected(unconnected)) => {
                write!(formatter, "{} is not connected", slot(unconnected))
            }
            Self::Gap(Gap::NoFile) => formatter.write_str("no file is chosen"),
            Self::FileUnreadable(reason) => write!(formatter, "the file cannot be read: {reason}"),
            Self::ParameterUnreadable { name, reason } => write!(formatter, "{name}: {reason}"),
            Self::NothingGiven { slot: read, from } => {
                write!(
                    formatter,
                    "{} reads {from}, which gives nothing",
                    slot(read)
                )
            }
            Self::NoSuchColumn { slot: read, column } => {
                write!(
                    formatter,
                    "{} reads a column {column:?} that is not there",
                    slot(read)
                )
            }
            Self::InputUnreadable { slot: read, reason } => {
                write!(formatter, "{}: {reason}", slot(read))
            }
            Self::StepsStopped => formatter.write_str("a step is refused or still to be completed"),
            Self::RunFailed(reason) => write!(formatter, "the steps could not run: {reason}"),
        }
    }
}

/// What a transform's steps run on: the table they start from and their
/// named inputs.
#[derive(Debug, Clone)]
pub struct Bindings {
    /// The name of the node whose table the steps start from.
    pub start_name: String,
    /// That table.
    pub start: Frame,
    /// The other inputs, each bound to what feeds it.
    pub inputs: Inputs,
}

/// What working out one node gave.
#[derive(Debug, Default)]
pub struct Worked {
    /// The columns of the table the node gives, or the columns an output
    /// would write, when they are known.
    pub columns: Option<Vec<ColumnDescription>>,
    /// What keeps the node from being worked out, in the order found.
    pub problems: Vec<Problem>,
    /// A transform's bindings, once the table its steps start from is known.
    pub bindings: Option<Bindings>,
    /// A transform's report of its steps, once they have run.
    pub report: Option<Report>,
    pub(crate) output: Option<Frame>,
}

/// What working out the graph gave, node by node.
#[derive(Debug, Default)]
pub struct Workings {
    nodes: BTreeMap<NodeId, Worked>,
}

impl Workings {
    /// What working out `node` gave.
    #[must_use]
    pub fn node(&self, node: &NodeId) -> Option<&Worked> {
        self.nodes.get(node)
    }

    /// Takes what working out `node` gave.
    pub fn take(&mut self, node: &NodeId) -> Option<Worked> {
        self.nodes.remove(node)
    }

    pub(crate) fn frame(&self, node: &NodeId) -> Option<&Frame> {
        self.nodes
            .get(node)
            .and_then(|worked| worked.output.as_ref())
    }

    fn has_column(&self, node: &NodeId, column: &str) -> bool {
        self.nodes
            .get(node)
            .and_then(|worked| worked.columns.as_ref())
            .is_some_and(|columns| columns.iter().any(|known| known.name() == column))
    }
}

const fn engine_format(format: Format) -> FileFormat {
    match format {
        Format::Parquet => FileFormat::Parquet,
        Format::Csv => FileFormat::Csv,
    }
}

/// The one retry policy of working the graph out. A walk fails as a whole when the engine ends
/// under it, since every frame it made belongs to that engine. The next request meets a new
/// engine, so the walk is made again once, on the same graph and under the same request. A failure
/// of any other kind, and a second end of the engine, is the caller's to report.
fn once_more<T>(
    request: Option<&RequestContext>,
    stop: &dyn Fn() -> bool,
    mut walk: impl FnMut() -> Result<Option<T>, EngineError>,
) -> Result<Option<T>, EngineError> {
    match walk() {
        Err(error) if error.is_engine_ended() => {
            if let Some(request) = request {
                request.check()?;
            }
            if stop() {
                return Ok(None);
            }
            walk()
        }
        outcome => outcome,
    }
}

struct NodeWalk<'a> {
    engine: &'a dyn Engine,
    request: &'a RequestContext,
    stop: &'a dyn Fn() -> bool,
}

impl Session {
    /// Works out every node of the graph in order. No rows are read, except
    /// the column a list input takes and what a step that needs a collect
    /// reads.
    ///
    /// # Errors
    ///
    /// When the engine could not complete an operation.
    pub fn work_out(&self, engine: &dyn Engine) -> Result<Workings, EngineError> {
        self.work_out_until(engine, &|| false)
            .map(|workings| workings.expect("an uninterrupted walk has a result"))
    }

    /// Works out the graph using the caller's request for every engine operation.
    ///
    /// # Errors
    ///
    /// Returns an engine failure if the request stops or an engine operation fails.
    /// An ordinary refusal stays in the graph workings.
    pub fn work_out_with(&self, context: EngineContext<'_>) -> Result<Workings, EngineError> {
        context.request.check()?;
        let workings = self.work_out_in_order(
            &self.graph().order(),
            context.engine,
            Some(context.request),
            &|| false,
        )?;
        context.request.check()?;
        Ok(workings.expect("an uninterrupted walk has a result"))
    }

    /// Works out the graph while the caller still needs it.
    ///
    /// Checks `stop` between nodes and between document steps. When it signals cancellation,
    /// discards the partial walk. An engine operation already in progress may finish first.
    ///
    /// # Errors
    ///
    /// When the engine could not complete an operation.
    pub fn work_out_until(
        &self,
        engine: &dyn Engine,
        stop: &impl Fn() -> bool,
    ) -> Result<Option<Workings>, EngineError> {
        self.work_out_in_order(&self.graph().order(), engine, None, stop)
    }

    /// Works out `targets` and the nodes they read, in graph order.
    ///
    /// Follows start tables, named inputs and written outputs. Missing target IDs contribute
    /// no work. Checks `stop` while tracing dependencies and while walking the resulting nodes,
    /// discarding partial work on cancellation.
    ///
    /// # Errors
    ///
    /// When the engine could not complete an operation.
    pub fn work_out_targets_until(
        &self,
        engine: &dyn Engine,
        targets: &[NodeId],
        stop: &impl Fn() -> bool,
    ) -> Result<Option<Workings>, EngineError> {
        let Some(order) = self.target_order(targets, stop) else {
            return Ok(None);
        };
        if order.is_empty() {
            return Ok(Some(Workings::default()));
        }
        self.work_out_in_order(&order, engine, None, stop)
    }

    /// Works out the graph from the workspace cache where results are current.
    ///
    /// The returned stage has yet to be published by the workspace. The same
    /// caller request governs engine work and the final cache checks.
    ///
    /// # Errors
    ///
    /// Returns an engine failure if the request stops or an engine operation fails.
    pub fn work_out_cached(
        &self,
        context: EngineContext<'_>,
        cache: &WorkedCache,
    ) -> Result<(Workings, WorkedCacheStage), EngineError> {
        context.request.check()?;
        let result = self.work_out_cached_in_order(
            &self.graph().order(),
            context.engine,
            Some(context.request),
            &|| false,
            cache,
        );
        context.request.check()?;
        result.map(|workings| workings.expect("an uninterrupted walk has a result"))
    }

    /// Works out the targets and their predecessors with the workspace cache.
    ///
    /// Discards a stopped walk and its cache stage. A completed walk's stage
    /// has yet to be published by the workspace.
    ///
    /// # Errors
    ///
    /// Returns an engine failure if an engine operation fails.
    pub fn work_out_targets_cached_until(
        &self,
        engine: &dyn Engine,
        targets: &[NodeId],
        stop: &impl Fn() -> bool,
        cache: &WorkedCache,
    ) -> Result<Option<(Workings, WorkedCacheStage)>, EngineError> {
        let Some(order) = self.target_order(targets, stop) else {
            return Ok(None);
        };
        self.work_out_cached_in_order(&order, engine, None, stop, cache)
    }

    fn target_order<'a>(
        &'a self,
        targets: &'a [NodeId],
        stop: &dyn Fn() -> bool,
    ) -> Option<Vec<&'a NodeId>> {
        let graph = self.graph();
        let mut required = BTreeSet::new();
        let mut pending: Vec<_> = targets.iter().collect();
        while let Some(id) = pending.pop() {
            if stop() {
                return None;
            }
            if let Some(node) = graph.node(id)
                && required.insert(id)
            {
                for reference in node.references() {
                    if stop() {
                        return None;
                    }
                    pending.push(reference.node());
                }
            }
        }
        if stop() {
            return None;
        }
        if required.is_empty() {
            return Some(Vec::new());
        }
        Some(
            graph
                .order()
                .into_iter()
                .filter(|id| required.contains(id))
                .collect(),
        )
    }

    /// One walk of `order` through the cache, again once if the engine ended during it.
    fn work_out_cached_in_order(
        &self,
        order: &[&NodeId],
        engine: &dyn Engine,
        request: Option<&RequestContext>,
        stop: &dyn Fn() -> bool,
        cache: &WorkedCache,
    ) -> Result<Option<(Workings, WorkedCacheStage)>, EngineError> {
        once_more(request, stop, || {
            self.walk_cached_in_order(order, engine, request, stop, cache)
        })
    }

    fn walk_cached_in_order(
        &self,
        order: &[&NodeId],
        engine: &dyn Engine,
        request: Option<&RequestContext>,
        stop: &dyn Fn() -> bool,
        cache: &WorkedCache,
    ) -> Result<Option<(Workings, WorkedCacheStage)>, EngineError> {
        if let Some(mut cache) = CacheWalk::new(cache, engine) {
            let Some(workings) = self.walk_in_order(
                order.iter().copied(),
                engine,
                request,
                stop,
                Some(&mut cache),
            )?
            else {
                return Ok(None);
            };
            if !cache.needs_validation() {
                return Ok((!stop()).then_some((workings, WorkedCacheStage::default())));
            }
            let files_current = cache.stage.revalidate_files();
            if cache.validate_generation()? && files_current {
                return Ok((!stop()).then(|| (workings, cache.into_stage())));
            }
        }
        self.walk_in_order(order.iter().copied(), engine, request, stop, None)
            .map(|workings| workings.map(|workings| (workings, WorkedCacheStage::default())))
    }

    /// One walk of `order` without the cache, again once if the engine ended during it.
    fn work_out_in_order(
        &self,
        order: &[&NodeId],
        engine: &dyn Engine,
        request: Option<&RequestContext>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Workings>, EngineError> {
        once_more(request, stop, || {
            self.walk_in_order(order.iter().copied(), engine, request, stop, None)
        })
    }

    fn walk_in_order<'a>(
        &self,
        order: impl IntoIterator<Item = &'a NodeId>,
        engine: &dyn Engine,
        request: Option<&RequestContext>,
        stop: &dyn Fn() -> bool,
        mut cache: Option<&mut CacheWalk<'_>>,
    ) -> Result<Option<Workings>, EngineError> {
        let mut workings = Workings::default();
        for id in order {
            if stop() {
                return Ok(None);
            }
            let local;
            let request = match request {
                Some(request) => request,
                None => {
                    local = RequestContext::local();
                    &local
                }
            };
            let walk = NodeWalk {
                engine,
                request,
                stop,
            };
            let candidate = cache.as_deref_mut().and_then(|cache| cache.key(self, id));
            if let Some(cache) = cache.as_deref_mut()
                && let Some((key, _)) = &candidate
                && let Some((entry, output)) = cache.restore(id, key)
                && let Some(worked) = entry.restore(key, output, &workings)
            {
                request.check()?;
                cache.use_entry(id, &entry);
                workings.nodes.insert(id.clone(), worked);
                continue;
            }
            let read = if let Some(cache) = cache.as_deref_mut()
                && let Some((key, _)) = &candidate
            {
                let Some(read) = cache.observe_read(key) else {
                    cache.reject_read();
                    break;
                };
                Some(read)
            } else {
                None
            };
            let Some(worked) = self.work_out_node(id, &workings, &walk)? else {
                return Ok(None);
            };
            if let Some(cache) = cache.as_deref_mut()
                && let Some((key, weight)) = candidate
            {
                if read.is_some_and(|read| !read.is_current()) {
                    // The caller discards this partial walk and uses the
                    // ordinary cold route under the same request.
                    cache.reject_read();
                    break;
                }
                cache.retain(id, key, weight, &worked);
            }
            workings.nodes.insert(id.clone(), worked);
        }
        Ok((!stop()).then_some(workings))
    }

    fn name_of(&self, node: &NodeId) -> String {
        self.graph()
            .node(node)
            .map_or_else(|| node.to_string(), |read| read.name().to_string())
    }

    fn work_out_node(
        &self,
        id: &NodeId,
        workings: &Workings,
        walk: &NodeWalk<'_>,
    ) -> Result<Option<Worked>, EngineError> {
        let Some(node) = self.graph().node(id) else {
            return Ok(Some(Worked::default()));
        };
        let mut worked = Worked {
            problems: self
                .graph()
                .gaps(id)
                .into_iter()
                .map(Problem::Gap)
                .collect(),
            ..Worked::default()
        };
        match node.body() {
            Body::Source { file } => {
                if let Some(file) = file {
                    let scanned = walk
                        .engine
                        .scan(
                            walk.request,
                            Path::new(&file.path),
                            engine_format(file.format),
                        )
                        .and_then(|frame| {
                            walk.engine
                                .columns(walk.request, &frame)
                                .map(|columns| (frame, columns))
                        });
                    match scanned {
                        Ok((frame, columns)) => {
                            worked.columns = Some(columns);
                            worked.output = Some(frame);
                        }
                        Err(QueryError::Rejected(error)) => worked
                            .problems
                            .push(Problem::FileUnreadable(error.to_string())),
                        Err(QueryError::Engine(error)) => return Err(error),
                    }
                }
            }
            Body::Parameters { values } => {
                for (name, parameter) in values {
                    match walk.engine.read_parameter(
                        walk.request,
                        &parameter.dtype,
                        &parameter.text,
                    ) {
                        Ok(_) => {}
                        Err(QueryError::Rejected(error)) => {
                            worked.problems.push(Problem::ParameterUnreadable {
                                name: name.clone(),
                                reason: error.to_string(),
                            });
                        }
                        Err(QueryError::Engine(error)) => return Err(error),
                    }
                }
            }
            Body::Output { written, .. } => {
                if let Some(reference) = written {
                    match workings
                        .nodes
                        .get(reference.node())
                        .and_then(|read| read.columns.clone())
                    {
                        Some(columns) => worked.columns = Some(columns),
                        None => worked.problems.push(Problem::NothingGiven {
                            slot: Slot::Written,
                            from: reference.node().clone(),
                        }),
                    }
                }
            }
            Body::Transform { start, inputs } => {
                if self
                    .work_out_transform(id, start.as_ref(), inputs, workings, &mut worked, walk)?
                    .is_none()
                {
                    return Ok(None);
                }
            }
        }
        Ok(Some(worked))
    }

    fn work_out_transform(
        &self,
        id: &NodeId,
        start: Option<&Reference>,
        inputs: &BTreeMap<InputName, dageist_graph::Input>,
        workings: &Workings,
        worked: &mut Worked,
        walk: &NodeWalk<'_>,
    ) -> Result<Option<()>, EngineError> {
        let mut bound = Inputs::new();
        for (name, input) in inputs {
            let Some(reference) = &input.from else {
                continue;
            };
            let slot = Slot::Input(name.clone());
            if let Err(problem) = self.bind(&mut bound, name, &slot, reference, workings, walk)? {
                worked.problems.push(problem);
            }
        }
        let Some(start) = start else {
            return Ok(Some(()));
        };
        let Some(frame) = workings.frame(start.node()) else {
            worked.problems.push(Problem::NothingGiven {
                slot: Slot::Start,
                from: start.node().clone(),
            });
            return Ok(Some(()));
        };
        let Some((document, _)) = self.document(id) else {
            return Ok(Some(()));
        };
        let context = EngineContext::new(walk.engine, walk.request);
        match document.run_frame_until(&bound, frame, walk.stop, context) {
            Ok(None) => return Ok(None),
            Ok(Some(report)) => {
                match report.output() {
                    Some(output) => match walk.engine.columns(walk.request, &output) {
                        Ok(columns) => {
                            worked.columns = Some(columns);
                            worked.output = Some(output);
                        }
                        Err(QueryError::Rejected(error)) => {
                            worked.problems.push(Problem::RunFailed(error.to_string()));
                        }
                        Err(QueryError::Engine(error)) => return Err(error),
                    },
                    None => worked.problems.push(Problem::StepsStopped),
                }
                worked.report = Some(report);
            }
            Err(RunError::Polars(error)) => {
                worked.problems.push(Problem::RunFailed(error.to_string()))
            }
            Err(RunError::Engine(error)) => return Err(error),
        }
        worked.bindings = Some(Bindings {
            start_name: self.name_of(start.node()),
            start: frame.clone(),
            inputs: bound,
        });
        Ok(Some(()))
    }

    /// Binds the input `name` of a transform to what `reference` names.
    fn bind(
        &self,
        bound: &mut Inputs,
        name: &InputName,
        slot: &Slot,
        reference: &Reference,
        workings: &Workings,
        walk: &NodeWalk<'_>,
    ) -> Result<Result<(), Problem>, EngineError> {
        let unreadable = |reason: String| Problem::InputUnreadable {
            slot: slot.clone(),
            reason,
        };
        let read = reference.node();
        match reference {
            Reference::Parameter { name: value, .. } => {
                let parameter = match self.graph().node(read).map(dageist_graph::Node::body) {
                    Some(Body::Parameters { values }) => values.get(value),
                    _ => None,
                };
                let Some(parameter) = parameter else {
                    return Ok(Err(unreadable(format!("there is no parameter {value}"))));
                };
                let value = match walk.engine.read_parameter(
                    walk.request,
                    &parameter.dtype,
                    &parameter.text,
                ) {
                    Ok(value) => value,
                    Err(QueryError::Rejected(error)) => {
                        return Ok(Err(unreadable(error.to_string())));
                    }
                    Err(QueryError::Engine(error)) => return Err(error),
                };
                Ok(bound
                    .add_parameter(name.as_str(), value)
                    .map_err(|error| unreadable(error.to_string())))
            }
            Reference::Table { .. } | Reference::Column { .. } => {
                let Some(frame) = workings.frame(read) else {
                    return Ok(Err(Problem::NothingGiven {
                        slot: slot.clone(),
                        from: read.clone(),
                    }));
                };
                if let Reference::Column { column, .. } = reference {
                    if !workings.has_column(read, column) {
                        return Ok(Err(Problem::NoSuchColumn {
                            slot: slot.clone(),
                            column: column.clone(),
                        }));
                    }
                    let values = match walk.engine.read_column(walk.request, frame, column) {
                        Ok(values) => values,
                        Err(QueryError::Rejected(error)) => {
                            return Ok(Err(unreadable(error.to_string())));
                        }
                        Err(QueryError::Engine(error)) => return Err(error),
                    };
                    Ok(bound
                        .add_column(name.as_str(), self.name_of(read), column, values)
                        .map_err(|error| unreadable(error.to_string())))
                } else {
                    Ok(bound
                        .add_frame(name.as_str(), self.name_of(read), frame)
                        .map_err(|error| unreadable(error.to_string())))
                }
            }
        }
    }
}
