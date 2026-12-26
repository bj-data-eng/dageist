//! Working out the graph: each node in order, from the tables and values the
//! nodes before it give.
//!
//! A source scans its file and reads the file's schema. A Parameters node parses each of its values
//! as its dtype: `Int64`, `Float64`, `Boolean`, `String` or `Date`. A transform binds the table its
//! steps start from and each named input to what feeds it. That table is the connected table, or,
//! where the transform's document starts otherwise, an empty table that the engine gives or the
//! table of a reader of a file. A connected table beside such a start is a [`Problem`]. A reader is
//! judged by the rules on its path and then read by the engine, which gives its columns before the
//! steps run. Then the transform runs its steps as a plan, which gives its table. Where the query
//! ends in a writer, the rules on the writer judge its path, its arguments and that table, and
//! nothing is written. An output takes the columns of the table it would write.
//!
//! A [`Problem`] reports on a node what stops it. Each node that reads a stopped node reports
//! [`Problem::NoTableGiven`]. An engine failure ends the entire attempt.
//!
//! Working out reads rows in two cases. An input that takes a list reads its column whole. A step
//! that needs a collect collects while its plan is built.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use dageist_editor::document::{
    ReaderRefusal, Report, RunError, Start, WriterRefusal, reader_file, writer_file,
};
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Call, ColumnDescription, EngineContext, Frame, GraphEngine, Inputs, Location,
};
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
    /// A table is connected to a transform whose query gives its own table at its start: an
    /// empty table or a reader.
    TableBesideStart,
    /// The reader of the start of a transform's query is refused, at its location in the start.
    StartRefused(ReaderRefusal),
    /// The writer of a transform's query is refused, at its location in the writer. The writer
    /// changes no row of the query's table, so the node still gives that table.
    WriterRefused(WriterRefusal),
    /// Reading the file of a source or of a reader failed; the message says why.
    FileUnreadable(String),
    /// A value of a Parameters node is not a value of its dtype.
    ParameterUnreadable {
        /// The value.
        name: ParameterName,
        /// Why.
        reason: String,
    },
    /// A slot reads a node that gives no table, because of its own problems.
    NoTableGiven {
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
    /// A slot's input could not be connected; the message says why.
    InputUnreadable {
        /// The slot.
        slot: Slot,
        /// Why.
        reason: String,
    },
    /// A step of the transform is refused or still to be completed, so the
    /// transform gives no table. Its steps' report says which and why.
    StepsStopped,
    /// Schema resolution of the transform's table failed; the message says why.
    SchemaResolutionFailed(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let slot = |slot: &Slot| match slot {
            Slot::Table => "the table the steps start from".to_owned(),
            Slot::Input(name) => format!("the input {name}"),
            Slot::Written => "the table written".to_owned(),
        };
        match self {
            Self::Gap(Gap::Unconnected(unconnected)) => {
                write!(formatter, "{} is not connected", slot(unconnected))
            }
            Self::Gap(Gap::NoFile) => formatter.write_str("no file is chosen"),
            Self::TableBesideStart => write!(
                formatter,
                "{}: the query gives its table at its start, so it takes no connected table. \
                 Disconnect the table",
                Location::of_start()
            ),
            Self::StartRefused(refusal) => refusal.fmt(formatter),
            Self::WriterRefused(refusal) => refusal.fmt(formatter),
            // The reason can be a fault of an argument of a reader and not of the file.
            Self::FileUnreadable(reason) => write!(formatter, "reading the file failed: {reason}"),
            Self::ParameterUnreadable { name, reason } => write!(formatter, "{name}: {reason}"),
            Self::NoTableGiven { slot: read, from } => {
                write!(
                    formatter,
                    "{} reads {from}, which gives no table",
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
            Self::SchemaResolutionFailed(reason) => {
                write!(formatter, "the steps could not run: {reason}")
            }
        }
    }
}

/// What a transform's steps run on: the table they start from and their
/// named inputs.
#[derive(Debug, Clone)]
pub struct Bindings {
    /// The name of the node whose table the steps start from, and `None` where the query gives
    /// its table at its start.
    pub table_name: Option<String>,
    /// The table the steps start from.
    pub table: Frame,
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
/// engine, so the walk is made again once, on the same graph and under the same request, and so
/// under the same deadline: the second walk has only what the first left. A failure of any other
/// kind, a second end of the engine and an engine that ran out of memory are the caller's to
/// report: the same walk takes the same memory again, so only a person asks it again.
fn once_more<T>(
    request: &RequestContext,
    stop: &dyn Fn() -> bool,
    mut walk: impl FnMut() -> Result<Option<T>, EngineError>,
) -> Result<Option<T>, EngineError> {
    match walk() {
        Err(error) if error.is_worth_asking_again() => {
            request.check()?;
            if stop() {
                return Ok(None);
            }
            walk()
        }
        outcome => outcome,
    }
}

struct NodeWalk<'a> {
    engine: &'a dyn GraphEngine,
    request: &'a RequestContext,
    stop: &'a dyn Fn() -> bool,
}

impl Session {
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
        context: EngineContext<'_, dyn GraphEngine>,
        cache: &WorkedCache,
    ) -> Result<(Workings, WorkedCacheStage), EngineError> {
        context.request.check()?;
        let result =
            self.work_out_cached_in_order(&self.graph().order(), context, &|| false, cache);
        context.request.check()?;
        result.map(|workings| workings.expect("an uninterrupted walk has a result"))
    }

    /// Works out the targets and their predecessors with the workspace cache, under the
    /// caller's request.
    ///
    /// Discards a stopped walk and its cache stage. A completed walk's stage
    /// has yet to be published by the workspace.
    ///
    /// # Errors
    ///
    /// Returns an engine failure if an engine operation fails.
    pub fn work_out_targets_cached_until(
        &self,
        context: EngineContext<'_, dyn GraphEngine>,
        targets: &[NodeId],
        stop: &impl Fn() -> bool,
        cache: &WorkedCache,
    ) -> Result<Option<(Workings, WorkedCacheStage)>, EngineError> {
        let Some(order) = self.target_order(targets, stop) else {
            return Ok(None);
        };
        self.work_out_cached_in_order(&order, context, stop, cache)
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

    /// One walk of `order` through the cache, again once if the engine ended during it, but not for
    /// memory.
    fn work_out_cached_in_order(
        &self,
        order: &[&NodeId],
        context: EngineContext<'_, dyn GraphEngine>,
        stop: &dyn Fn() -> bool,
        cache: &WorkedCache,
    ) -> Result<Option<(Workings, WorkedCacheStage)>, EngineError> {
        once_more(context.request, stop, || {
            self.walk_cached_in_order(order, context, stop, cache)
        })
    }

    fn walk_cached_in_order(
        &self,
        order: &[&NodeId],
        context: EngineContext<'_, dyn GraphEngine>,
        stop: &dyn Fn() -> bool,
        cache: &WorkedCache,
    ) -> Result<Option<(Workings, WorkedCacheStage)>, EngineError> {
        if let Some(mut cache) = CacheWalk::new(cache, context.engine) {
            let Some(workings) =
                self.walk_in_order(order.iter().copied(), context, stop, Some(&mut cache))?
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
        self.walk_in_order(order.iter().copied(), context, stop, None)
            .map(|workings| workings.map(|workings| (workings, WorkedCacheStage::default())))
    }

    fn walk_in_order<'a>(
        &self,
        order: impl IntoIterator<Item = &'a NodeId>,
        context: EngineContext<'_, dyn GraphEngine>,
        stop: &dyn Fn() -> bool,
        mut cache: Option<&mut CacheWalk<'_>>,
    ) -> Result<Option<Workings>, EngineError> {
        let mut workings = Workings::default();
        let request = context.request;
        for id in order {
            if stop() {
                return Ok(None);
            }
            let walk = NodeWalk {
                engine: context.engine,
                request,
                stop,
            };
            let candidate = cache.as_deref_mut().and_then(|cache| cache.key(self, id));
            if let Some(cache) = cache.as_deref_mut()
                && let Some((key, _)) = &candidate
                && let Some((entry, frames)) = cache.restore(id, key)
                && let Some(mut worked) = entry.restore(key, frames, &workings)
            {
                request.check()?;
                cache.use_entry(id, &entry);
                self.judge_writer(id, &mut worked);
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
            let Some(mut worked) = self.work_out_node(id, &workings, &walk)? else {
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
            // Judged after the work is kept, which holds no writer.
            self.judge_writer(id, &mut worked);
            workings.nodes.insert(id.clone(), worked);
        }
        Ok((!stop()).then_some(workings))
    }

    /// Adds the refusal of the writer of the query of the transform `id` to what `worked` reports.
    /// The writer changes no row, so the key of the work holds no writer, and the writer is judged
    /// on the work that is restored too.
    fn judge_writer(&self, id: &NodeId, worked: &mut Worked) {
        let Some(writer) = self
            .document(id)
            .and_then(|(document, _)| document.writer())
        else {
            return;
        };
        let table = worked.report.as_ref().and_then(Report::table_schema);
        if let Err(refusal) = writer_file(writer.call(), table, self.folder()) {
            worked.problems.push(Problem::WriterRefused(refusal));
        }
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
        // A query that gives its table at its start needs no connected table, so its table is no
        // gap. The graph knows no document.
        let gives_its_table = self
            .document(id)
            .is_some_and(|(document, _)| *document.start() != Start::ConnectedTable);
        let mut worked = Worked {
            problems: self
                .graph()
                .gaps(id)
                .into_iter()
                .filter(|gap| !(gives_its_table && *gap == Gap::Unconnected(Slot::Table)))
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
                    match walk.engine.parse_parameter(
                        walk.request,
                        &parameter.dtype,
                        &parameter.value,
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
                        None => worked.problems.push(Problem::NoTableGiven {
                            slot: Slot::Written,
                            from: reference.node().clone(),
                        }),
                    }
                }
            }
            Body::Transform { table, inputs } => {
                if self
                    .work_out_transform(id, table.as_ref(), inputs, workings, &mut worked, walk)?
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
        table: Option<&Reference>,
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
        let Some((document, _)) = self.document(id) else {
            return Ok(Some(()));
        };
        let (table_name, frame) = match (document.start(), table) {
            (Start::ConnectedTable, None) => return Ok(Some(())),
            (Start::ConnectedTable, Some(table)) => {
                let Some(frame) = workings.frame(table.node()) else {
                    worked.problems.push(Problem::NoTableGiven {
                        slot: Slot::Table,
                        from: table.node().clone(),
                    });
                    return Ok(Some(()));
                };
                (Some(self.name_of(table.node())), frame.clone())
            }
            (Start::Empty | Start::Reader(_), Some(_)) => {
                worked.problems.push(Problem::TableBesideStart);
                return Ok(Some(()));
            }
            (Start::Reader(reader), None) => match self.read_start(reader.call(), walk)? {
                Ok(frame) => (None, frame),
                Err(problem) => {
                    worked.problems.push(problem);
                    return Ok(Some(()));
                }
            },
            (Start::Empty, None) => match walk.engine.empty_frame(walk.request) {
                Ok(frame) => (None, frame),
                Err(QueryError::Rejected(error)) => {
                    worked
                        .problems
                        .push(Problem::SchemaResolutionFailed(error.to_string()));
                    return Ok(Some(()));
                }
                Err(QueryError::Engine(error)) => return Err(error),
            },
        };
        let context = EngineContext::new(walk.engine, walk.request);
        match document.run_frame_until(&bound, &frame, walk.stop, context) {
            Ok(None) => return Ok(None),
            Ok(Some(report)) => {
                match report.output() {
                    Some(output) => match walk.engine.columns(walk.request, &output) {
                        Ok(columns) => {
                            worked.columns = Some(columns);
                            worked.output = Some(output);
                        }
                        Err(QueryError::Rejected(error)) => {
                            worked
                                .problems
                                .push(Problem::SchemaResolutionFailed(error.to_string()));
                        }
                        Err(QueryError::Engine(error)) => return Err(error),
                    },
                    None => worked.problems.push(Problem::StepsStopped),
                }
                worked.report = Some(report);
            }
            Err(RunError::SchemaResolution(error)) => worked
                .problems
                .push(Problem::SchemaResolutionFailed(error.to_string())),
            Err(RunError::Engine(error)) => return Err(error),
        }
        worked.bindings = Some(Bindings {
            table_name,
            table: frame,
            inputs: bound,
        });
        Ok(Some(()))
    }

    /// The frame of the reader of a start, whose columns are read before the steps run, as a
    /// source's are: a file that cannot be read is a problem of the node, and not of a step.
    fn read_start(
        &self,
        reader: &Call,
        walk: &NodeWalk<'_>,
    ) -> Result<Result<Frame, Problem>, EngineError> {
        let path = match reader_file(reader, self.folder()) {
            Ok(path) => path,
            Err(refusal) => return Ok(Err(Problem::StartRefused(refusal))),
        };
        let read = walk
            .engine
            .read_file(walk.request, reader, &path)
            .and_then(|frame| walk.engine.columns(walk.request, &frame).map(|_| frame));
        match read {
            Ok(frame) => Ok(Ok(frame)),
            Err(QueryError::Rejected(error)) => Ok(Err(Problem::FileUnreadable(error.to_string()))),
            Err(QueryError::Engine(error)) => Err(error),
        }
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
                let value = match walk.engine.parse_parameter(
                    walk.request,
                    &parameter.dtype,
                    &parameter.value,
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
                    return Ok(Err(Problem::NoTableGiven {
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
