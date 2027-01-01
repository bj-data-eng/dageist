//! Native schema resolution, expression tracing and counted execution for admitted documents.

use std::cell::OnceCell;
use std::sync::Arc;

use dageist_catalog::allowed::{self, Context, ContextPosition, Outer};
use dageist_catalog::call::{JOIN_WHERE, durations, join_where_suffix, patterns};
use dageist_catalog::{
    Body, BodyGives, EXPR_ROLLING, Entry, Finish, GroupValues, Kind, Parameter,
    is_given_a_constant_body,
};
use dageist_engine_contract::polars::{DurationUse, QueryError, QuestionContext, TemporalDtype};
use dageist_engine_contract::{
    AllowedStep, BuildError, Call, Change, ColumnChange, ColumnValues, Counted, DocumentExecution,
    DocumentGate, DocumentMode, Dtype, EngineError, Expression, ExpressionDtypes, InputBinding,
    Inputs, Location, NativeOutcome, NativeStep, OperationResult, RequestContext, Resolution, Root,
    Rule, RunCause, Segment, StepDecision, StepId, StepRefusal, StepRows, Value, WalkTurn,
};
use polars::lazy::frame::LazyGroupBy;
use polars::prelude::{
    DataFrame, DataType, Expr, IdxSize, IntoLazy, LazyFrame, PolarsError, Schema as NativeSchema,
    SchemaRef,
};
use polars_plan::dsl::EvalVariant;

use crate::InProcessEngine;
use crate::catalog::{
    Argument, Arguments, Build, Conditional, ElementScope, WindowIn, builder, group_aggregates,
    group_conditions, group_keys, is_of_binary_written_as_json, list_lookup, named_apart,
    written_columns,
};
use crate::engine::handle_error;
use crate::inputs::{literal, table, validate_handles};
use crate::plan_check::{accumulates_a_scalar_in_a_group, evaluates_a_body_for_each_element};
use crate::polars_types::{from_polars_dtype, from_polars_schema, try_to_polars_dtype};
use crate::values::first_values_of_column;

mod admission;

pub(crate) use admission::reader as admit_reader;
#[cfg(feature = "test-util")]
pub(crate) use admission::writer as admit_writer;

fn native_diagnostic(error: PolarsError) -> Arc<EngineError> {
    Arc::new(crate::catalog::engine_error("", error))
}

// Builder-side probes retain native dtypes for rules that depend on the actual arrays,
// grouping fields and receiver. Only their observations cross the execution interface.
enum NativeResolution {
    Dtype(DataType),
    Several(Vec<DataType>),
    Unfinished,
    NoContext,
    Refused(PolarsError),
}

impl NativeResolution {
    fn observed(self) -> Resolution {
        match self {
            Self::Dtype(dtype) => Resolution::Dtype(from_polars_dtype(&dtype)),
            Self::Several(dtypes) => {
                Resolution::Several(dtypes.iter().map(from_polars_dtype).collect())
            }
            Self::Unfinished => Resolution::Unfinished,
            Self::NoContext => Resolution::NoContext,
            Self::Refused(error) => Resolution::Refused(native_diagnostic(error)),
        }
    }
}

/// Executes one in-process document transaction with the editor's gate.
pub(crate) fn execute_native<'doc>(
    engine: &InProcessEngine,
    request: &RequestContext,
    inputs: &Inputs,
    mode: DocumentMode<'_>,
    steps: &[StepId],
    gate: &mut dyn DocumentGate<'doc>,
) -> OperationResult<Option<DocumentExecution>> {
    let stopped = || matches!(&mode, DocumentMode::SchemaResolution { stop, .. } if stop());
    if stopped() {
        return Ok(None);
    }
    request.check().map_err(QueryError::Engine)?;
    let (mut frame, working, preview) = match &mode {
        DocumentMode::SchemaResolution { source, .. } => {
            let frame = engine
                .frame_native(source)
                .map_err(|error| QueryError::Rejected(handle_error(error)))?;
            (frame.clone(), None, None)
        }
        DocumentMode::Counted(source) => {
            let rows = engine
                .working_rows_native(source)
                .map_err(|error| QueryError::Rejected(handle_error(error)))?;
            (rows.clone().lazy(), Some(rows), None)
        }
        DocumentMode::Preview { source, limit } => {
            let rows = engine
                .working_rows_native(source)
                .map_err(|error| QueryError::Rejected(handle_error(error)))?;
            (rows.clone().lazy(), None, Some((rows, *limit)))
        }
    };
    validate_handles(engine, inputs).map_err(QueryError::Rejected)?;
    crate::startup::ensure();

    let mut arenas = preview
        .is_none()
        .then(|| (Default::default(), Default::default()));
    let mut read_schema = |frame: &mut LazyFrame| {
        if let Some((plans, expressions)) = &mut arenas {
            if let Ok(schema) = frame.schema_with_arenas(plans, expressions) {
                return Ok(schema);
            }
            // A failed conversion can consume both arenas. The ordinary retry preserves
            // its diagnostic, and any following step uses its own Polars plan.
            arenas = None;
            *frame = own_plan(frame.clone());
        }
        frame.clone().collect_schema()
    };
    frame = if preview.is_none() {
        own_plan(frame)
    } else {
        frame
    };
    let mut schema = if let Some((rows, _)) = preview {
        rows.schema().clone()
    } else {
        let schema = read_schema(&mut frame);
        request.check().map_err(QueryError::Engine)?;
        schema.map_err(|error| QueryError::Rejected(crate::catalog::engine_error("", error)))?
    };
    let source = from_polars_schema(&schema);
    let mut prefix = Some(frame);
    let questions = QuestionContext::new(engine, request);
    let facts = inputs.facts(engine, request);
    let mut observations: Vec<NativeStep> = Vec::new();
    let mut counted_steps = Vec::new();
    let mut preview_schema = None;
    let mut preview_refusal = None;

    for (index, id) in steps.iter().enumerate() {
        if stopped() {
            return Ok(None);
        }
        request.check().map_err(QueryError::Engine)?;
        let input_schema = preview_schema
            .as_ref()
            .or_else(|| {
                observations
                    .last()
                    .and_then(|observed| match &observed.outcome {
                        NativeOutcome::Valid { schema, .. } => Some(schema),
                        NativeOutcome::Refused(_) => None,
                    })
            })
            .unwrap_or(&source);
        let turn = gate.decide(WalkTurn {
            index,
            id,
            ordinal: index,
            schema: input_schema,
            input_facts: &facts,
            questions,
        });
        if stopped() {
            return Ok(None);
        }
        request.check().map_err(QueryError::Engine)?;
        let StepDecision::Allow(allowed) = turn.map_err(QueryError::Engine)? else {
            prefix = None;
            break;
        };
        if allowed.index != index || allowed.id != id || allowed.ordinal != index {
            return Err(QueryError::Engine(EngineError::invalid_execution(
                "allowed calls do not match the walk turn",
            )));
        }
        let admitted = admission::validate(&allowed);
        if stopped() {
            return Ok(None);
        }
        request.check().map_err(QueryError::Engine)?;
        admitted.map_err(|error| QueryError::Rejected(EngineError::backend(error)))?;
        let StepRun {
            expressions,
            written,
            result,
        } = run_step_with_schema(
            engine,
            &allowed,
            inputs,
            prefix.take().expect("a running document has a plan"),
            &schema,
            RunMode::Traced(questions),
            &mut read_schema,
        )
        .map_err(QueryError::Engine)?;
        let outcome = match result {
            Ok((next, next_schema)) => {
                prefix = Some(next);
                if preview.is_some() {
                    preview_schema = Some(from_polars_schema(&next_schema));
                    schema = next_schema;
                    continue;
                }
                let changes = changed_columns(&schema, &next_schema, &written);
                let output = from_polars_schema(&next_schema);
                schema = next_schema;
                if working.is_some() {
                    counted_steps.push(allowed);
                }
                NativeOutcome::Valid {
                    schema: output,
                    changes,
                }
            }
            Err(refusal) if preview.is_some() => {
                preview_refusal = Some(refusal);
                break;
            }
            Err(refusal) => NativeOutcome::Refused(refusal),
        };
        observations.push(NativeStep {
            index,
            id: id.clone(),
            expressions,
            outcome,
            rows: StepRows::NotCounted,
        });
        if prefix.is_none() {
            break;
        }
    }

    if stopped() {
        return Ok(None);
    }
    request.check().map_err(QueryError::Engine)?;
    if let Some((_, limit)) = preview {
        let rows = prefix
            .map(|frame| {
                frame
                    .limit(IdxSize::try_from(limit).unwrap_or(IdxSize::MAX))
                    .collect()
                    .map(|rows| engine.working_rows_from_native(rows))
                    .map_err(|error| QueryError::Rejected(crate::catalog::engine_error("", error)))
            })
            .transpose();
        request.check().map_err(QueryError::Engine)?;
        return Ok(Some(DocumentExecution::Preview {
            rows: rows?,
            refusal: preview_refusal,
        }));
    }
    if let Some(working) = working {
        count_steps(
            engine,
            inputs,
            working,
            &counted_steps,
            &mut observations,
            questions,
        )
        .map_err(QueryError::Engine)?;
    }
    request.check().map_err(QueryError::Engine)?;
    let output = prefix.map(|frame| {
        let frame = if let Some((plans, expressions)) = arenas {
            let frame = own_plan(frame);
            frame.set_cached_arena(plans, expressions);
            frame
        } else {
            frame
        };
        match &mode {
            DocumentMode::SchemaResolution { source, .. } if steps.is_empty() => {
                engine.frame_of_no_steps(frame, source)
            }
            _ => engine.frame_from_lazy(frame),
        }
    });
    Ok(Some(DocumentExecution::Report {
        source,
        steps: observations,
        output,
    }))
}

fn count_steps(
    engine: &InProcessEngine,
    inputs: &Inputs,
    working: &DataFrame,
    steps: &[AllowedStep<'_>],
    observations: &mut [NativeStep],
    questions: QuestionContext<'_>,
) -> Result<(), EngineError> {
    let mut frame = working.clone();
    let mut failed: Option<StepId> = None;
    for (step, observed) in steps.iter().zip(observations) {
        questions.request.check()?;
        let NativeOutcome::Valid { changes, .. } = &observed.outcome else {
            break;
        };
        if let Some(failed) = &failed {
            observed.rows = StepRows::NotReached {
                failed: failed.clone(),
            };
            continue;
        }
        let Ok((next, _)) = run_step(
            engine,
            step,
            inputs,
            frame.clone().lazy(),
            frame.schema(),
            RunMode::Counted(questions),
        )?
        .result
        else {
            // A native build could stop despite having resolved the step's schema.
            break;
        };
        let counted = next.collect().and_then(|collected| {
            counted(frame.height(), &collected, changes).map(|count| (collected, count))
        });
        match counted {
            Ok((collected, count)) => {
                observed.rows = StepRows::Counted(count);
                frame = collected;
            }
            Err(error) => {
                observed.rows = StepRows::Failed(Arc::new(crate::catalog::engine_error("", error)));
                failed = Some(step.id.clone());
            }
        }
    }
    Ok(())
}

/// The result of building one admitted step and facts from building its expressions.
struct StepRun {
    expressions: Vec<ExpressionDtypes>,
    written: Vec<String>,
    result: Result<(LazyFrame, SchemaRef), StepRefusal>,
}

// Start with a fresh Polars cache, leaving any sibling LazyFrames with their own arenas.
pub(crate) fn own_plan(frame: LazyFrame) -> LazyFrame {
    let optimizations = frame.get_current_optimizations();
    LazyFrame::from_logical_plan(frame.logical_plan, optimizations)
}

// Counted replay still checks authored values through the request.
#[derive(Clone, Copy)]
enum RunMode<'a> {
    Traced(QuestionContext<'a>),
    Counted(QuestionContext<'a>),
}

impl<'a> RunMode<'a> {
    const fn questions(self) -> QuestionContext<'a> {
        match self {
            Self::Traced(questions) | Self::Counted(questions) => questions,
        }
    }

    const fn is_traced(self) -> bool {
        matches!(self, Self::Traced(_))
    }
}

fn run_step(
    engine: &InProcessEngine,
    step: &AllowedStep<'_>,
    inputs: &Inputs,
    input: LazyFrame,
    schema: &SchemaRef,
    mode: RunMode<'_>,
) -> Result<StepRun, EngineError> {
    run_step_with_schema(engine, step, inputs, input, schema, mode, |frame| {
        frame.clone().collect_schema()
    })
}

fn run_step_with_schema(
    engine: &InProcessEngine,
    step: &AllowedStep<'_>,
    inputs: &Inputs,
    input: LazyFrame,
    schema: &SchemaRef,
    mode: RunMode<'_>,
    read_schema: impl FnOnce(&mut LazyFrame) -> Result<SchemaRef, PolarsError>,
) -> Result<StepRun, EngineError> {
    let base = Location::of_step(step.index, Some(step.id.clone()));
    let trace = mode.is_traced();
    let mut builder = Builder {
        engine,
        inputs,
        questions: mode.questions(),
        probe: trace.then(|| DataFrame::empty_with_schema(schema).lazy()),
        blind: trace && step.unjudged,
        unread: OnceCell::new(),
        element: None,
        in_a_body_of_elements: false,
        struct_body: None,
        given: Vec::new(),
        given_columns: Vec::new(),
        base: base.clone(),
        path: Vec::new(),
        positions: Vec::new(),
        traces: Vec::new(),
        written: Vec::new(),
        grouping: None,
        conditions: Vec::new(),
        schema: schema.clone(),
        reading: Some(schema.clone()),
    };
    let mut frame = match builder.step(step, input) {
        Ok(frame) => frame,
        Err(Stop::Engine(error)) => return Err(error),
        Err(Stop::Located { path, cause }) => {
            let cause = cause.ok_or_else(|| {
                EngineError::invalid_execution("an admitted step contains a hole")
            })?;
            let location = path.into_iter().fold(base, Location::then);
            return Ok(StepRun {
                result: Err(StepRefusal::new(location, *cause)),
                expressions: builder.traces,
                written: Vec::new(),
            });
        }
    };
    let mut result = read_schema(&mut frame)
        .map(|schema| (frame, schema))
        .map_err(|error| builder.polars_refusal(error));
    // A run asks its rules by the dtypes that Polars gives of the parts. Where the walk did not
    // judge a part and one of these dtypes was not looked up, no rule was asked of it, so the step
    // that Polars takes is refused before it reads a row. Polars' own refusal stays the answer.
    if result.is_ok()
        && let Some(path) = builder.unread.get()
    {
        let location = path.iter().cloned().fold(base.clone(), Location::then);
        result = Err(StepRefusal::new(
            location,
            RunCause::NotAllowed(allowed::rule_refusal(Rule::DtypeOfEachValueIsRead)),
        ));
    }
    // The plan of a step that holds a `list.agg`, an `arr.agg`, an `arr.eval` or a
    // `cumulative_eval` is checked before anything evaluates it: see
    // [`evaluates_a_body_for_each_element`], which carries the memory safety of the rule.
    if let Ok((built, _)) = &result {
        let bodies = checked_bodies(step);
        if !bodies.is_empty() {
            match evaluates_a_body_for_each_element(built, &CHECKED_VARIANTS) {
                Ok(false) => {}
                Ok(true) => {
                    // The plan does not say which call of the step the body is of.
                    let location = match bodies.as_slice() {
                        [(path, _)] => path.iter().cloned().fold(base.clone(), Location::then),
                        _ => base.clone(),
                    };
                    result = Err(StepRefusal::new(
                        location,
                        RunCause::NotAllowed(allowed::rule_refusal(
                            Rule::AggregatedBodyIsNoConstant,
                        )),
                    ));
                }
                Err(error) => result = Err(builder.polars_refusal(error)),
            }
        }
    }
    // A `cumulative_eval` of a scalar that a group evaluates can read past the end of a buffer,
    // so the plan is checked for one, whatever the walk could tell of the value: see
    // [`accumulates_a_scalar_in_a_group`].
    if let Ok((built, _)) = &result
        && checked_bodies(step)
            .iter()
            .any(|(_, gives)| *gives == BodyGives::ValuePerPrefix)
    {
        match accumulates_a_scalar_in_a_group(built) {
            Ok(false) => {}
            Ok(true) => {
                result = Err(StepRefusal::new(
                    base.clone(),
                    RunCause::NotAllowed(allowed::rule_refusal(
                        Rule::CumulativeEvalFollowsNoScalarInAGroup,
                    )),
                ));
            }
            Err(error) => result = Err(builder.polars_refusal(error)),
        }
    }
    let mut written = Vec::new();
    if trace && result.is_ok() {
        match builder.written_names(schema) {
            Ok(names) => written = names,
            Err(error) => {
                result = Err(StepRefusal::new(
                    base,
                    RunCause::SchemaResolution(native_diagnostic(error)),
                ));
            }
        }
    }
    Ok(StepRun {
        expressions: builder.traces,
        written,
        result,
    })
}

/// The calls of Polars whose bodies the plan of a step is checked for: those of `list.agg`, of
/// `arr.agg`, of `arr.eval`, without `as_list` too, in case Polars makes a body a constant after it
/// takes it for a column, and of `cumulative_eval` with `min_samples=0`.
const CHECKED_VARIANTS: [EvalVariant; 5] = [
    EvalVariant::ListAgg,
    EvalVariant::ArrayAgg,
    EvalVariant::Array { as_list: false },
    EvalVariant::Array { as_list: true },
    EvalVariant::Cumulative { min_samples: 0 },
];

/// The path from a step to each body whose plan is checked, at any depth, and what its call makes
/// of it: those of `list.agg`, `arr.agg`, `arr.eval` and `cumulative_eval`.
fn checked_bodies(step: &AllowedStep<'_>) -> Vec<(Vec<Segment>, BodyGives)> {
    let mut found = Vec::new();
    let mut path = Vec::new();
    bodies_of_a_call(step.call, &mut path, &mut found);
    for (at, method) in step.methods.iter().enumerate() {
        path.push(Segment::Method(at));
        bodies_of_a_call(method, &mut path, &mut found);
        path.pop();
    }
    found
}

fn bodies_of_a_call(
    call: &Call,
    path: &mut Vec<Segment>,
    found: &mut Vec<(Vec<Segment>, BodyGives)>,
) {
    let entry = dageist_catalog::entry(call.entry_id());
    for argument in call.arguments() {
        path.push(Segment::Parameter(argument.parameter().to_owned()));
        if let Some(gives) = entry
            .and_then(|entry| entry.parameter(argument.parameter()))
            .map(Parameter::body_gives)
            && matches!(
                gives,
                BodyGives::Aggregated | BodyGives::Arrayed | BodyGives::ValuePerPrefix
            )
        {
            found.push((path.clone(), gives));
        }
        bodies_of_a_value(argument.value(), path, found);
        path.pop();
    }
}

fn bodies_of_a_value(
    value: &Value,
    path: &mut Vec<Segment>,
    found: &mut Vec<(Vec<Segment>, BodyGives)>,
) {
    let mut under = |segment: Segment, value: &Value, path: &mut Vec<Segment>| {
        path.push(segment);
        bodies_of_a_value(value, path, found);
        path.pop();
    };
    match value {
        Value::Expression(expression) => {
            if let Root::Call(root) = expression.root() {
                path.push(Segment::Root);
                bodies_of_a_call(root, path, found);
                path.pop();
            }
            for (at, method) in expression.methods().iter().enumerate() {
                path.push(Segment::Method(at));
                bodies_of_a_call(method, path, found);
                path.pop();
            }
        }
        Value::List(items) => {
            for (at, item) in items.iter().enumerate() {
                under(Segment::Item(at), item, path);
            }
        }
        Value::Pairs(pairs) => {
            for (at, (key, entry)) in pairs.iter().enumerate() {
                under(Segment::Key(at), key, path);
                under(Segment::Value(at), entry, path);
            }
        }
        _ => {}
    }
}

/// Whether the build asks the judge of a body as it is written before it builds the body. A test
/// of the check of the plan turns it off, to reach that check with a body that the judge refuses.
fn asks_the_judge() -> bool {
    #[cfg(test)]
    {
        !tests::PAST_THE_JUDGE.get()
    }
    #[cfg(not(test))]
    {
        true
    }
}

/// Whether the argument is a connected list without any following calls.
fn is_a_list_alone(inputs: &Inputs, value: &Value) -> bool {
    matches!(
        value,
        Value::Expression(expression)
            if expression.methods().is_empty()
                && matches!(expression.root(), Root::Input(name)
                    if matches!(inputs.get(name), Some(InputBinding::List(_))))
    )
}

/// An empty table of the schema of `table`, if Polars can work it out.
fn probe_of(table: LazyFrame) -> Option<LazyFrame> {
    let mut table = table;
    let schema = table.collect_schema().ok()?;
    Some(DataFrame::empty_with_schema(&schema).lazy())
}

/// Where building stopped, and why.
enum Stop {
    Located {
        path: Vec<Segment>,
        /// Why, or `None` where it stopped at a hole.
        cause: Option<Box<RunCause>>,
    },
    Engine(EngineError),
}

/// An expression partway built: an expression, or a condition that waits for
/// its next method.
enum Built {
    Expr(Expr),
    Condition(Conditional),
}

/// The call that groups a step: how it is built, with what, and the keys it groups by.
struct Grouping {
    build: fn(LazyFrame, &Arguments) -> Result<LazyGroupBy, BuildError>,
    arguments: Arguments,
    keys: Vec<Expr>,
}

impl Grouping {
    /// The grouping of `frame` by the call that groups, with the keys and the windows it has.
    fn of(&self, frame: LazyFrame) -> Option<LazyGroupBy> {
        (self.build)(frame, &self.arguments).ok()
    }
}

struct Builder<'a> {
    engine: &'a InProcessEngine,
    inputs: &'a Inputs,
    questions: QuestionContext<'a>,
    /// An empty table of the schema the step starts from, when the dtypes of
    /// expressions are wanted.
    probe: Option<LazyFrame>,
    /// Whether the tables could not follow the dtype of the step's expressions to their ends, so
    /// that what the dtypes Polars gives say of a call that Polars panics on, the tables did not.
    blind: bool,
    /// In a step with a part that the walk did not judge, the path to the first part whose dtypes
    /// a rule was to be asked by and that was not looked up.
    unread: OnceCell<Vec<Segment>>,
    /// The scope of `element()` while a body is built, and `None` outside one, or where the dtypes
    /// are not wanted.
    element: Option<ElementScope>,
    /// Whether the expression being built is a part of a body over the elements, whether or not
    /// the dtypes are wanted.
    in_a_body_of_elements: bool,
    /// Where the innermost body around the expression being built is one over the fields of a
    /// struct, the dtypes of the structs it follows, none where none is known.
    struct_body: Option<Vec<DataType>>,
    /// The dtypes of the expressions the call built last was given, by the names of its
    /// parameters.
    given: Vec<(String, Dtype)>,
    /// Every dtype of each expression the call built last was given, by the names of its
    /// parameters, where an argument gives several columns too.
    given_columns: Vec<(String, Dtype)>,
    base: Location,
    path: Vec<Segment>,
    /// The named positions, of a step and of the expressions inside it, that
    /// hold the expression being built, outermost first.
    positions: Vec<ContextPosition>,
    traces: Vec<ExpressionDtypes>,
    /// The expressions the step writes as columns, named as they are written.
    written: Vec<Expr>,
    /// The grouping the step makes, once its call is built: the aggregates and the predicates
    /// after it are evaluated on the rows of each group.
    grouping: Option<Grouping>,
    /// The conditions the calls of `having` after the group by keep its groups for, each with the
    /// path to the call it was given in.
    conditions: Vec<(Vec<Segment>, Expr)>,
    /// The schema of the table the step reads, against which Polars resolves the keys of a group
    /// by.
    schema: SchemaRef,
    /// The schema of the table that the expression being built reads its columns from, which the
    /// index column of an `Expr.rolling` is looked up in: that of the step, of the other table of
    /// a join's `right_on`, or of both tables for a predicate of `join_where`, and `None` where
    /// Polars resolves no schema of them.
    reading: Option<SchemaRef>,
}

/// What a step's call after the call that groups is, where another call is given.
const GROUPED_METHOD: &str = "a `LazyGroupBy` method, such as `having` or `agg`";
/// What ends a step that groups, where its last call is another.
const GROUPED_END: &str = "a `LazyGroupBy` method such as `agg` to end the step";
/// What a step is, where another call is given.
const FRAME_METHOD: &str = "a `LazyFrame` method";
/// The root of an expression, where another call is given.
const EXPRESSION_ROOT: &str =
    "a function call that is the root of an expression, such as `polars.col` or `polars.when`";
/// What follows the root function of an expression, where another call is given.
const EXPRESSION_METHOD: &str =
    "an `Expr` method, or `then`, `when` or `otherwise` after `polars.when(...)`";

impl Builder<'_> {
    fn operation(&self, call: &Call) -> Result<(&'static Entry, Build), Stop> {
        dageist_catalog::entry(call.entry_id())
            .and_then(|entry| Some((entry, builder(&entry.id())?)))
            .ok_or_else(|| {
                Stop::Engine(EngineError::invalid_execution(format!(
                    "no builder for {:?}",
                    call.entry_id()
                )))
            })
    }

    fn stop<T>(&self, cause: RunCause) -> Result<T, Stop> {
        Err(Stop::Located {
            path: self.path.clone(),
            cause: Some(Box::new(cause)),
        })
    }

    /// The catalogue's result, with its error located at the parameter it names.
    fn built<T>(&self, result: Result<T, BuildError>) -> Result<T, Stop> {
        result.map_err(|error| {
            let mut path = self.path.clone();
            let parameter = match &error {
                BuildError::Missing { parameter }
                | BuildError::WrongKind { parameter, .. }
                | BuildError::UnknownChoice { parameter, .. }
                | BuildError::OutOfRange { parameter, .. }
                | BuildError::NotAPattern { parameter, .. }
                | BuildError::NotADuration { parameter, .. }
                | BuildError::NotATimeZone { parameter, .. }
                | BuildError::OverLimit { parameter, .. }
                | BuildError::Held { parameter, .. }
                | BuildError::Repeated { parameter } => Some(parameter.to_string()),
                BuildError::UnknownParameter { parameter } => Some(parameter.clone()),
                BuildError::OutOfOrder { .. }
                | BuildError::NanosecondDatetime(_)
                | BuildError::Rejected(_) => None,
            };
            path.extend(parameter.map(Segment::Parameter));
            Stop::Located {
                path,
                cause: Some(Box::new(RunCause::Build(error))),
            }
        })
    }

    fn checked<E>(
        &self,
        answer: Result<(), QueryError<E>>,
        rejected: impl FnOnce(E) -> BuildError,
    ) -> Result<(), Stop> {
        match answer {
            Ok(()) => Ok(()),
            Err(QueryError::Rejected(error)) => self.built(Err(rejected(error))),
            Err(QueryError::Engine(error)) => Err(Stop::Engine(error)),
        }
    }

    /// Whether the root function of an expression may stand in the named
    /// positions that hold the expression, as the named rules beside the
    /// tables of allowed combinations say: `element` is given only in a pivot's
    /// aggregate. Nothing else is asked of the tables here. A row of the
    /// context table was measured with the expression ending at one entry,
    /// with one argument, such as a bare `element()` or a `lit(1)` without an
    /// explicit dtype, so it cannot judge a root call that other arguments or
    /// more methods follow. Where no named position holds the expression,
    /// there is nothing to ask. Polars decides the rest when the step is
    /// built.
    fn allowed_in_context(&self, entry: &Entry) -> Result<(), Stop> {
        let Some(context) = Context::from_context_positions(&self.positions) else {
            return Ok(());
        };
        // A body over the elements is a scope of its own, in which `element` stands in any
        // context.
        if entry.id().as_str() == "polars.element" && self.in_a_body_of_elements {
            return Ok(());
        }
        // A struct body is a scope too, in which `field` stands in any context.
        if entry.id().as_str() == "polars.field" && self.struct_body.is_some() {
            return Ok(());
        }
        match allowed::rule_forbids(entry, context) {
            Ok(()) => Ok(()),
            Err(refusal) => self.stop(RunCause::NotAllowed(refusal)),
        }
    }

    /// A call of an entry that cannot stand where the document put it, in place of the call
    /// `expected` names. A document cannot hold one, so this is not reached.
    fn out_of_order<T>(&self, expected: &'static str, entry: &Entry) -> Result<T, Stop> {
        self.built(Err(BuildError::OutOfOrder {
            expected: expected.into(),
            found: format!("`{}`", entry.id().as_str()).into(),
        }))
    }

    fn step(&mut self, step: &AllowedStep<'_>, input: LazyFrame) -> Result<LazyFrame, Stop> {
        let call = step.call;
        let (entry, build) = self.operation(call)?;
        let arguments = self.arguments(call, entry, &[])?;
        if entry.id().as_str() == JOIN_WHERE {
            self.predicates_are_elementwise(call, &arguments)?;
        }
        match build {
            Build::Frame(build) => {
                if self.probe.is_some() {
                    self.written = self.built(written_columns(entry, &arguments))?;
                }
                self.built(build(input, &arguments))
            }
            Build::Grouping(build) => {
                self.grouping = Some(Grouping {
                    build,
                    keys: self.built(group_keys(entry, &arguments))?,
                    arguments: arguments.clone(),
                });
                let positional = match arguments.get("by") {
                    None => 0,
                    Some(Argument::Many(items)) => items.len(),
                    Some(_) => 1,
                };
                let mut group = self.built(build(input, &arguments))?;
                for (at, method) in step.methods.iter().enumerate() {
                    self.path.push(Segment::Method(at));
                    let (method_entry, build) = self.operation(method)?;
                    let arguments = self.arguments(method, method_entry, &[])?;
                    match build {
                        Build::GroupedMethod(build) => {
                            if Outer::Having.step_and_parameter().0 == method.entry_id() {
                                self.remember_conditions(&arguments)?;
                            }
                            group = self.built(build(group, &arguments))?
                        }
                        Build::GroupedEnd(build) => {
                            // The calls that finish a group by without aggregates of their own,
                            // `agg` given none and `len`, read no column of the table. The others,
                            // as the sum, the first values and the head, aggregate every column
                            // that is no key, which is a column read, so no window is in a
                            // group by they finish without a column of the table to size it by.
                            // Neither panic is one of a grouping by windows: with keys, Polars does
                            // not lower it to the streaming group by, and without keys it uses
                            // window nodes of its own.
                            let by_values = !entry.groups_by_windows();
                            match Finish::of(method_entry).filter(|_| by_values) {
                                Some(Finish::Rows) => {
                                    self.keys_make_values(positional)?;
                                    self.window_reads_no_column(positional, &[], &arguments)?;
                                }
                                Some(Finish::Aggregates) => {
                                    let aggregates = self.built(group_aggregates(&arguments))?;
                                    self.window_reads_no_column(
                                        positional,
                                        &aggregates,
                                        &arguments,
                                    )?;
                                }
                                Some(Finish::EveryColumn) | None => {}
                            }
                            return self.built(build(group, &arguments));
                        }
                        _ => return self.out_of_order(GROUPED_METHOD, method_entry),
                    }
                    self.path.pop();
                }
                // A step that groups is finished by its last call, which it cannot be made
                // without.
                self.out_of_order(GROUPED_END, entry)
            }
            _ => self.out_of_order(FRAME_METHOD, entry),
        }
    }

    /// The columns that the predicates of `call`, a `join_where`, read: those of the table the
    /// step begins with and of its second table `second`, `None` where Polars resolves no schema of
    /// the second or two columns take one name.
    fn columns_of_both(&self, call: &Call, second: LazyFrame) -> Option<NativeSchema> {
        let second = second.clone().collect_schema().ok()?;
        crate::catalog::columns_of_a_join_where(&self.schema, &second, join_where_suffix(call))
    }

    /// Refuses a `join_where` whose predicate Polars' own analysis says is not elementwise, over
    /// the columns of both tables. Where those columns or the analysis of a predicate are not
    /// known, Polars gives its own refusal.
    fn predicates_are_elementwise(&self, call: &Call, arguments: &Arguments) -> Result<(), Stop> {
        let second = self.built(arguments.table("other"))?;
        let Some(both) = self.columns_of_both(call, second) else {
            return Ok(());
        };
        let predicates = self.built(arguments.expressions("predicates"))?;
        let Some(at) = crate::catalog::predicate_that_is_not_elementwise(&predicates, &both) else {
            return Ok(());
        };
        Err(Stop::Located {
            path: vec![
                Segment::Parameter("predicates".to_owned()),
                Segment::Item(at),
            ],
            cause: Some(Box::new(RunCause::NotAllowed(allowed::rule_refusal(
                Rule::JoinWherePredicateIsElementwise,
            )))),
        })
    }

    /// Keeps the conditions of a call of `having`, with the location of each.
    fn remember_conditions(&mut self, arguments: &Arguments) -> Result<(), Stop> {
        let conditions = self.built(group_conditions(arguments))?;
        for (at, condition) in conditions.into_iter().enumerate() {
            let mut path = self.path.clone();
            path.extend([
                Segment::Parameter("predicates".to_owned()),
                Segment::Item(at),
            ]);
            self.conditions.push((path, condition));
        }
        Ok(())
    }

    /// Refuses a group by where Polars' own analysis of its keys, conditions and aggregates says
    /// that none reads a column of the table, one key is not a scalar and a window is in one of
    /// them: the engine plans the window without a column of the table to size it by. `positional`
    /// is how many keys are given by position, and `aggregates` are those of the call that finishes
    /// the group by, those given by position first, as `by` and `aggs` place them.
    fn window_reads_no_column(
        &self,
        positional: usize,
        aggregates: &[Expr],
        finishing: &Arguments,
    ) -> Result<(), Stop> {
        let Some(Grouping { keys, .. }) = &self.grouping else {
            return Ok(());
        };
        let conditions: Vec<Expr> = self
            .conditions
            .iter()
            .map(|(_, condition)| condition.clone())
            .collect();
        let Some(window) = crate::catalog::window_resolved_without_a_column(
            keys,
            &conditions,
            aggregates,
            &self.schema,
        ) else {
            return Ok(());
        };
        let refusal = allowed::rule_refusal(Rule::GroupWindowReadsTheTable);
        // The path ends at the method that finishes the group by, which is not the location of
        // the window.
        let mut path = self.path.clone();
        path.pop();
        let in_keys = |at: usize| {
            if at < positional {
                [Segment::Parameter("by".to_owned()), Segment::Item(at)]
            } else {
                [
                    Segment::Parameter("named_by".to_owned()),
                    Segment::Value(at - positional),
                ]
            }
        };
        match window {
            WindowIn::Key(at) => path.extend(in_keys(at)),
            WindowIn::Condition(at) => path = self.conditions[at].0.clone(),
            WindowIn::Aggregate(at) => {
                let given = match finishing.get("aggs") {
                    None => 0,
                    Some(Argument::Many(items)) => items.len(),
                    Some(_) => 1,
                };
                path = self.path.clone();
                path.extend(if at < given {
                    [Segment::Parameter("aggs".to_owned()), Segment::Item(at)]
                } else {
                    [
                        Segment::Parameter("named_aggs".to_owned()),
                        Segment::Value(at - given),
                    ]
                });
            }
        }
        Err(Stop::Located {
            path,
            cause: Some(Box::new(RunCause::NotAllowed(refusal))),
        })
    }

    /// Refuses a group by that counts its groups where Polars' own analysis of its keys says its
    /// streaming engine panics on the plan of the groups, at the key that makes it: no key
    /// depends on the table and one is not a scalar, as Polars resolves it against the schema
    /// the step reads. `positional` is how many keys are given by position, which are placed
    /// under `by`, and the rest under `named_by`.
    fn keys_make_values(&self, positional: usize) -> Result<(), Stop> {
        let Some(Grouping { keys, .. }) = &self.grouping else {
            return Ok(());
        };
        let Some(at) = crate::catalog::key_that_panics_a_count_of_groups(keys, &self.schema) else {
            return Ok(());
        };
        let refusal = allowed::rule_refusal(Rule::GroupKeysDependOnTheTable);
        let mut path = self.path.clone();
        // The path ends at the method that finishes the group by, which is not the location of
        // the key.
        path.pop();
        path.extend(if at < positional {
            [Segment::Parameter("by".to_owned()), Segment::Item(at)]
        } else {
            [
                Segment::Parameter("named_by".to_owned()),
                Segment::Value(at - positional),
            ]
        });
        Err(Stop::Located {
            path,
            cause: Some(Box::new(RunCause::NotAllowed(refusal))),
        })
    }

    /// The names of the columns the step writes, as Polars names the
    /// expressions it was given against the table the step was given.
    ///
    /// # Errors
    ///
    /// When Polars cannot name them, which the step it accepted is not
    /// expected to come to.
    fn written_names(&self, given: &SchemaRef) -> Result<Vec<String>, PolarsError> {
        if self.written.is_empty() {
            return Ok(Vec::new());
        }
        DataFrame::empty_with_schema(given)
            .lazy()
            .select(self.written.clone())
            .collect_schema()
            .map(|schema| schema.iter_names().map(ToString::to_string).collect())
    }

    /// The columns of both tables of `call`, a `join_where`, where they are known.
    fn schema_of_both(&self, call: &Call) -> Result<Option<SchemaRef>, Stop> {
        let Some(Value::Table(name)) = call.argument("other") else {
            return Ok(None);
        };
        let second = table(self.engine, self.inputs, name).map_err(Stop::Engine)?;
        Ok(second
            .and_then(|second| self.columns_of_both(call, second))
            .map(Arc::new))
    }

    /// Refuses the index column and the durations of the `Expr.rolling` call `call` of `entry`,
    /// whose durations are `durations`, as the walk does, on the dtype of the index column in the
    /// table that the expression reads. Polars checks neither inside a group, where a duration
    /// that it refuses elsewhere gives wrong values or a panic.
    fn rolled_index(
        &self,
        call: &Call,
        entry: &Entry,
        durations: &[(&'static str, &str, DurationUse)],
    ) -> Result<(), Stop> {
        let (Some(schema), Some(Value::Columns(names))) =
            (&self.reading, call.argument("index_column"))
        else {
            return Ok(());
        };
        let [index] = names.as_slice() else {
            return Ok(());
        };
        let dtype = schema.get(index).map(from_polars_dtype);
        if let Some((rule, said)) =
            allowed::forbids_window_index(entry.id().as_str(), index, dtype.as_ref())
        {
            let mut path = self.path.clone();
            path.push(Segment::Parameter("index_column".to_owned()));
            return Err(Stop::Located {
                path,
                cause: Some(Box::new(RunCause::NotAllowed(
                    allowed::rule_refusal_because(rule, &said),
                ))),
            });
        }
        let Some(on) = TemporalDtype::of_a_window_key(dtype.as_ref()) else {
            return Ok(());
        };
        for &(parameter, duration, using) in durations {
            self.checked(
                self.questions
                    .engine
                    .check_duration(self.questions.request, duration, using, &on),
                |error| BuildError::NotADuration {
                    parameter: parameter.into(),
                    error,
                },
            )?;
        }
        Ok(())
    }

    /// Where the dtypes are wanted and the columns of both tables of `call`, a `join_where`, are
    /// known, makes the probe an empty table of them, and gives the probe it replaces.
    fn probe_of_both(&mut self, call: &Call) -> Result<Option<LazyFrame>, Stop> {
        let Some(Value::Table(name)) = call.argument("other") else {
            return Ok(None);
        };
        let Some(second) = table(self.engine, self.inputs, name).map_err(Stop::Engine)? else {
            return Ok(None);
        };
        if self.probe.is_none() {
            return Ok(None);
        }
        let Some(both) = self.columns_of_both(call, second) else {
            return Ok(None);
        };
        Ok(self
            .probe
            .replace(DataFrame::empty_with_schema(&both).lazy()))
    }

    /// The scope of a body over `body` that the call `call` of `entry` is given: of the values of
    /// the groups it makes, or of the elements of the lists or arrays it follows, whose dtypes are
    /// `receivers`. `None` where the dtypes are not wanted or are not known.
    fn scope_of_a_body(
        &self,
        body: Body,
        entry: &'static Entry,
        call: &Call,
        receivers: &[DataType],
    ) -> Option<ElementScope> {
        let table = self.probe.as_ref()?.clone().collect_schema().ok()?;
        match body {
            Body::GroupValues => ElementScope::of_the_groups(entry, call, &table),
            Body::ListElements | Body::ArrayElements | Body::PrefixElements => {
                Some(ElementScope::of_the_elements(body, receivers, table))
            }
            // A struct body gives no element of its own.
            Body::StructFields => None,
        }
    }

    /// The arguments of `call`, a method after a value of the dtypes `receivers`, or a call that
    /// follows no value, built, and checked as the catalogue checks them.
    fn arguments(
        &mut self,
        call: &Call,
        entry: &'static Entry,
        receivers: &[DataType],
    ) -> Result<Arguments, Stop> {
        let id = entry.id().as_str();
        let mut given: Vec<(&str, Argument)> = Vec::new();
        let mut dtypes_given: Vec<(String, Dtype)> = Vec::new();
        let mut columns_given: Vec<(String, Dtype)> = Vec::new();
        for argument in call.arguments() {
            self.path
                .push(Segment::Parameter(argument.parameter().to_owned()));
            // A body that may be a constant, where the call gives the value of a scalar one, is
            // refused before it is built, at its place: the walk refuses it first, and may not
            // walk every call. The check of the plan below holds what this judge cannot follow.
            let parameter = entry.parameter(argument.parameter());
            if parameter.is_some_and(|parameter| parameter.body().is_some())
                && asks_the_judge()
                && is_given_a_constant_body(call)
            {
                return self.stop(RunCause::NotAllowed(allowed::rule_refusal(
                    Rule::AggregatedBodyIsNoConstant,
                )));
            }
            let position = ContextPosition::of_parameter(id, argument.parameter());
            self.positions.extend(position);
            let body = entry
                .parameter(argument.parameter())
                .and_then(Parameter::body);
            // A predicate of `join_where` sees the columns of both tables, which it is judged
            // against as the other arguments are against the table of the step.
            let before_both = if id == JOIN_WHERE && argument.parameter() == "predicates" {
                self.probe_of_both(call)?
            } else {
                None
            };
            // An expression in a position that is evaluated against another
            // table's columns, as a join's `right_on` is, sees that table's.
            let other = match position {
                Some(ContextPosition::Outer(outer)) => outer
                    .evaluated_against()
                    .and_then(|name| call.argument(name)),
                _ => None,
            };
            let from_table = match other {
                Some(Value::Table(name)) => {
                    table(self.engine, self.inputs, name).map_err(Stop::Engine)?
                }
                _ => None,
            };
            let from_another_table = from_table.is_some();
            let read_before = self.reading.clone();
            if id == JOIN_WHERE && argument.parameter() == "predicates" {
                self.reading = self.schema_of_both(call)?;
            }
            let own = from_table.map(|table| {
                self.reading = table.clone().collect_schema().ok();
                let own = self.probe.take();
                self.probe = own.as_ref().and_then(|_| probe_of(table));
                own
            });
            // A body is built in its own scope, of the table that it reads, and then the scope
            // around it is that of the calls that follow.
            let outside = body.map(|body| {
                let in_a_struct = self.struct_body.take();
                if body == Body::StructFields {
                    // The scopes of elements around the body stay, and `field` reads the struct.
                    let mut structs: Vec<DataType> = Vec::new();
                    for dtype in receivers {
                        if matches!(dtype, DataType::Struct(_)) && !structs.contains(dtype) {
                            structs.push(dtype.clone());
                        }
                    }
                    self.struct_body = Some(structs);
                    return (None, in_a_struct);
                }
                let scope = self.scope_of_a_body(body, entry, call, receivers);
                let in_a_list =
                    std::mem::replace(&mut self.in_a_body_of_elements, body.is_over_elements());
                let elements = std::mem::replace(&mut self.element, scope);
                (Some((elements, in_a_list)), in_a_struct)
            });
            let built = self.argument(argument.value());
            if let Some((elements, in_a_struct)) = outside {
                if let Some((scope, in_a_list)) = elements {
                    (self.element, self.in_a_body_of_elements) = (scope, in_a_list);
                }
                self.struct_body = in_a_struct;
            }
            if let Some(own) = own {
                self.probe = own;
            }
            let built = built?;
            self.reading = read_before;
            // A connected list that a method looks the value up in is one list of its values, as
            // Polars asks for them: a series of their dtype is a collection nested as the value is,
            // which Polars deprecates as ambiguous and warns of.
            let built = match built {
                Argument::Expression(expression)
                    if list_lookup(&entry.id()) == Some(argument.parameter())
                        && is_a_list_alone(self.inputs, argument.value()) =>
                {
                    Argument::Expression(expression.implode(true))
                }
                other => other,
            };
            // What Polars panics on is not executed: a value of a dtype the tables do not judge,
            // given to a method that depends on the inner dtype, as a `List` of lists is. A body
            // is no value that the method is given.
            if !from_another_table && body.is_none() {
                let dtypes: Vec<_> = self
                    .argument_dtypes(&built)
                    .iter()
                    .map(from_polars_dtype)
                    .collect();
                for dtype in &dtypes {
                    let judged =
                        allowed::refuse_an_argument_not_judged(entry, argument.parameter(), dtype)
                            .and_then(|()| {
                                let null_literal = matches!(
                                    argument.value(),
                                    Value::Expression(given)
                                        if allowed::holds_a_null_literal(
                                            given,
                                            given.methods().len(),
                                        )
                                );
                                allowed::rule_forbids_a_cast(
                                    call,
                                    Some(argument.parameter()),
                                    &allowed::dtype_a_cast_reads(dtype.clone(), null_literal),
                                )
                            })
                            // The walk refuses a `Struct` bound of `clip` that it can tell. One
                            // that it cannot, as arithmetic on a `Struct`, Polars panics on.
                            .and_then(|()| {
                                allowed::rule_forbids_a_struct_bound(
                                    entry,
                                    argument.parameter(),
                                    dtype,
                                )
                            });
                    if let Err(refusal) = judged {
                        return self.stop(RunCause::NotAllowed(refusal));
                    }
                    columns_given.push((argument.parameter().to_owned(), dtype.clone()));
                }
                if let [dtype] = dtypes.as_slice() {
                    dtypes_given.push((argument.parameter().to_owned(), dtype.clone()));
                }
            }
            if let Some(before) = before_both {
                self.probe = Some(before);
            }
            given.push((argument.parameter(), built));
            if position.is_some() {
                self.positions.pop();
            }
            self.path.pop();
        }
        // A separator given as a literal is a pattern where the call takes it so, and is
        // refused at its location as one: Polars would refuse it only at execution. In a traced
        // execution the walk refuses an invalid pattern first, and a step it refuses is not
        // built; this asks Polars of what the walk let through, and of an execution that is not
        // traced.
        for (parameter, pattern) in patterns(call, entry) {
            let typed_expression = entry.parameters().iter().any(|known| {
                known.name() == parameter && matches!(known.kind(), Kind::Expression(_))
            });
            if typed_expression {
                self.checked(
                    self.questions
                        .engine
                        .check_pattern(self.questions.request, pattern),
                    |error| BuildError::NotAPattern {
                        parameter: parameter.into(),
                        error,
                    },
                )?;
            }
        }
        self.given = dtypes_given;
        self.given_columns = columns_given;
        self.built(
            Arguments::for_entry(entry, given)
                .map(|arguments| arguments.reading_scalars_without_dtype_of(call)),
        )
    }

    fn argument(&mut self, value: &Value) -> Result<Argument, Stop> {
        Ok(match value {
            Value::Expression(expression) => Argument::Expression(self.expression(expression)?),
            Value::Columns(names) => Argument::Columns(names.clone()),
            Value::Field(name) => Argument::Field(name.clone()),
            Value::Integer(integer) => Argument::Integer(*integer),
            Value::Float(float) => Argument::Float(*float),
            Value::String(string) => Argument::String(string.clone()),
            Value::Boolean(boolean) => Argument::Boolean(*boolean),
            Value::Choice(word) => Argument::Choice(word.clone()),
            Value::Dtype(dtype) => {
                Argument::Dtype(try_to_polars_dtype(dtype.as_dtype()).map_err(|error| {
                    Stop::Located {
                        path: Vec::new(),
                        cause: Some(Box::new(RunCause::SchemaResolution(native_diagnostic(
                            error,
                        )))),
                    }
                })?)
            }
            Value::Duration(duration) => Argument::Duration(duration.clone()),
            Value::Pattern(pattern) => Argument::Pattern(pattern.clone()),
            Value::TimeZone(zone) => Argument::TimeZone(zone.clone()),
            Value::Path(path) => Argument::Path(path.clone()),
            Value::None => Argument::PythonNone,
            Value::Table(name) => {
                match table(self.engine, self.inputs, name).map_err(Stop::Engine)? {
                    Some(table) => Argument::Table(table),
                    None => return self.stop(RunCause::UnknownTable(name.clone())),
                }
            }
            Value::Pairs(pairs) => {
                let mut built = Vec::with_capacity(pairs.len());
                for (at, (key, entry)) in pairs.iter().enumerate() {
                    self.path.push(Segment::Key(at));
                    let key = self.argument(key)?;
                    self.path.pop();
                    self.path.push(Segment::Value(at));
                    let entry = self.argument(entry)?;
                    self.path.pop();
                    built.push((key, entry));
                }
                Argument::Pairs(built)
            }
            Value::List(items) => {
                let mut built = Vec::with_capacity(items.len());
                for (at, item) in items.iter().enumerate() {
                    self.path.push(Segment::Item(at));
                    built.push(self.argument(item)?);
                    self.path.pop();
                }
                Argument::Many(built)
            }
        })
    }

    /// Builds `expression` method by method, and, when the dtypes are wanted,
    /// works out the dtype of each prefix of it.
    fn expression(&mut self, expression: &Expression) -> Result<Expr, Stop> {
        let location = self
            .path
            .iter()
            .cloned()
            .fold(self.base.clone(), Location::then);
        let from_element = matches!(
            expression.root(),
            Root::Call(call) if dageist_catalog::entry(call.entry_id())
                .and_then(GroupValues::of) == Some(GroupValues::Reads)
        );
        self.path.push(Segment::Root);
        let mut state = match expression.root() {
            Root::Input(name) => {
                match literal(self.engine, self.inputs, name).map_err(Stop::Engine)? {
                    Some(literal) => Built::Expr(literal),
                    None => return self.stop(RunCause::UnknownInput(name.clone())),
                }
            }
            // A step with a hole is not built.
            Root::Hole => {
                return Err(Stop::Located {
                    path: self.path.clone(),
                    cause: None,
                });
            }
            Root::Call(call) => {
                let (entry, build) = self.operation(call)?;
                self.allowed_in_context(entry)?;
                let arguments = self.arguments(call, entry, &[])?;
                self.refuse_the_structs_not_measured(entry, None)?;
                match build {
                    Build::Function(build) => Built::Expr(self.built(build(&arguments))?),
                    Build::Condition(build) => Built::Condition(self.built(build(&arguments))?),
                    _ => return self.out_of_order(EXPRESSION_ROOT, entry),
                }
            }
        };
        self.path.pop();
        let root = self.traced(&state, from_element);
        let mut methods = Vec::with_capacity(expression.methods().len());
        for (at, method) in expression.methods().iter().enumerate() {
            self.path.push(Segment::Method(at));
            // A duration literal is a duration string where the call takes it so, and is refused at
            // its location when Polars does not parse it as one for the `Datetime` it is applied
            // to, whose dtype, time unit and time zone included, is the one the value before the
            // call has where it is resolved, and the finest `Datetime` otherwise: Polars would
            // refuse it only at execution, or panic. In a traced execution the walk refuses an
            // invalid duration first, and a step it refuses is not built; this asks Polars of what
            // the walk let through, and of an execution that is not traced.
            let (method_entry, build) = self.operation(method)?;
            let durations = durations(method, method_entry);
            if method_entry.id().as_str() == EXPR_ROLLING {
                self.rolled_index(method, method_entry, &durations)?;
            }
            let follows_the_value =
                |using: DurationUse| !using.follows_a_key() && !using.follows_an_index();
            if durations
                .iter()
                .any(|(.., using)| follows_the_value(*using))
            {
                let value = match self.in_the_scope(&state).as_deref() {
                    Some([dtype]) => Some(NativeResolution::Dtype(dtype.clone())),
                    _ => self.resolve(&state, from_element),
                };
                let temporal = match value {
                    Some(NativeResolution::Dtype(DataType::Date)) => TemporalDtype::Date,
                    Some(NativeResolution::Dtype(dtype @ DataType::Datetime(..))) => {
                        match from_polars_dtype(&dtype) {
                            Dtype::Datetime(unit, zone) => TemporalDtype::Datetime(unit, zone),
                            _ => TemporalDtype::Unknown,
                        }
                    }
                    _ => TemporalDtype::Unknown,
                };
                for &(parameter, duration, using) in &durations {
                    if !follows_the_value(using) {
                        continue;
                    }
                    self.checked(
                        self.questions.engine.check_duration(
                            self.questions.request,
                            duration,
                            using,
                            &temporal,
                        ),
                        |error| BuildError::NotADuration {
                            parameter: parameter.into(),
                            error,
                        },
                    )?;
                }
            }
            // What Polars panics on is refused before it is asked, as the rule says, by the dtype
            // the value before the call has: a panic of its own may not be recovered from. Where
            // the tables lost the dtype, as after a list of lists, they said nothing of the call,
            // so what they record of the dtype Polars gives is asked of it here.
            let followed: Vec<DataType> = self.receivers(&state, from_element);
            let receivers: Vec<_> = followed.iter().map(from_polars_dtype).collect();
            // The builder of `json_encode` puts a check of `Binary` in the plan, which reads the
            // dtype wherever Polars evaluates the call, as in the aggregate of a `pivot`. So a run
            // leaves that refusal to the check, and asks `json_encode` of no rule by a receiver.
            let encodes = method_entry.id().as_str() == "Expr.struct.json_encode";
            for receiver in &receivers {
                let judged = if encodes {
                    Ok(())
                } else {
                    allowed::rule_forbids_a_receiver(method_entry, receiver)
                };
                let judged = judged.and_then(|()| {
                    let read = allowed::dtype_a_cast_reads(
                        receiver.clone(),
                        allowed::holds_a_null_literal(expression, at),
                    );
                    allowed::rule_forbids_a_receiver_as_called(method, &read)
                });
                let refused = judged.and_then(|()| {
                    if self.blind {
                        allowed::refuse_a_receiver_not_judged(method_entry, receiver)
                    } else {
                        Ok(())
                    }
                });
                if let Err(refusal) = refused {
                    return self.stop(RunCause::NotAllowed(refusal));
                }
            }
            let arguments = self.arguments(method, method_entry, &followed)?;
            // The length of a window follows the key it is given, which the arguments are built to
            // tell: a key that is not given has no bearing on its length.
            for &(parameter, duration, using) in &durations {
                if !using.follows_a_key() {
                    continue;
                }
                let key = self
                    .given
                    .iter()
                    .find(|(name, _)| name == "by")
                    .map(|(_, dtype)| dtype);
                let Some(on) = TemporalDtype::of_a_window_key(key) else {
                    continue;
                };
                self.checked(
                    self.questions.engine.check_duration(
                        self.questions.request,
                        duration,
                        using,
                        &on,
                    ),
                    |error| BuildError::NotADuration {
                        parameter: parameter.into(),
                        error,
                    },
                )?;
            }
            if self.blind {
                let given: Vec<(&str, Dtype)> = self
                    .given
                    .iter()
                    .map(|(name, dtype)| (name.as_str(), dtype.clone()))
                    .collect();
                for receiver in &receivers {
                    if let Err(refusal) = allowed::refuse_a_call_the_tables_refuse_after_lists(
                        method_entry,
                        receiver,
                        &given,
                    ) {
                        return self.stop(RunCause::NotAllowed(refusal));
                    }
                    self.refuse_the_structs_not_measured(method_entry, Some(receiver))?;
                    self.refuse_a_struct_beside_a_null(method_entry, receiver)?;
                }
            }
            state = match (build, state) {
                (Build::Expression(build), Built::Expr(receiver)) => {
                    Built::Expr(self.built(build(receiver, &arguments))?)
                }
                (Build::Expression(build), Built::Condition(condition)) => {
                    let receiver = self.built(condition.into_expr())?;
                    Built::Expr(self.built(build(receiver, &arguments))?)
                }
                (Build::ConditionMethod(build), Built::Condition(condition)) => {
                    Built::Condition(self.built(build(condition, &arguments))?)
                }
                (Build::ConditionEnd(build), Built::Condition(condition)) => {
                    Built::Expr(self.built(build(condition, &arguments))?)
                }
                _ => return self.out_of_order(EXPRESSION_METHOD, method_entry),
            };
            let resolution = self.traced(&state, from_element);
            if encodes
                && let Some(NativeResolution::Refused(error)) = &resolution
                && is_of_binary_written_as_json(error)
            {
                return self.stop(RunCause::NotAllowed(allowed::rule_refusal(
                    Rule::JsonEncodeTakesNoBinary,
                )));
            }
            self.path.pop();
            methods.push(resolution);
        }
        if let (Some(root), true) = (root, self.probe.is_some()) {
            self.traces.push(ExpressionDtypes::new(
                location,
                root.observed(),
                methods
                    .into_iter()
                    .flatten()
                    .map(NativeResolution::observed)
                    .collect(),
            ));
        }
        match state {
            Built::Expr(expr) => Ok(expr),
            Built::Condition(condition) => self.built(condition.into_expr()),
        }
    }

    /// Refuses the call of `entry` built last, in a step with a part that the walk did not judge,
    /// where it puts a `List` or an `Array` of `Struct` beside values that the tables did not
    /// measure it beside.
    fn refuse_the_structs_not_measured(
        &self,
        entry: &'static Entry,
        receiver: Option<&Dtype>,
    ) -> Result<(), Stop> {
        if !self.blind {
            return Ok(());
        }
        let given: Vec<(&str, &Dtype)> = self
            .given_columns
            .iter()
            .map(|(name, dtype)| (name.as_str(), dtype))
            .collect();
        match allowed::refuse_struct_values_not_measured(entry, receiver, &given) {
            Ok(()) => Ok(()),
            Err(refusal) => self.stop(RunCause::NotAllowed(refusal)),
        }
    }

    /// Refuses the operator of `entry` built last, in a step with a part that the walk did not
    /// judge, where it puts a null beside a `Struct`, or the other way round, that holds a field
    /// the clause of `struct-arithmetic-needs-numbers` refuses, by the dtypes Polars resolves. The
    /// walk cannot tell arithmetic on a `Struct`, and it may not know the dtype of a field. Nothing
    /// is asked where a dtype does not resolve here: of the value followed, or of the argument.
    fn refuse_a_struct_beside_a_null(
        &self,
        entry: &'static Entry,
        receiver: &Dtype,
    ) -> Result<(), Stop> {
        for (_, argument) in &self.given_columns {
            let held = match (receiver, argument) {
                (Dtype::Struct(_), Dtype::Null) => receiver,
                (Dtype::Null, Dtype::Struct(_)) => argument,
                _ => continue,
            };
            if let Err(refusal) = allowed::rule_forbids_a_struct_beside_a_null(entry, held) {
                return self.stop(RunCause::NotAllowed(refusal));
            }
        }
        Ok(())
    }

    /// The dtypes of the value `state` is, which a call that follows it is given: the one dtype it
    /// has, or, where its root is `element()` or its scope gives it several, one for each column of
    /// values of the scope. None of a value that is not finished, as a condition with no `then`.
    fn receivers(&self, state: &Built, from_element: bool) -> Vec<DataType> {
        if !from_element {
            let expr = match state {
                Built::Expr(expr) => expr.clone(),
                Built::Condition(condition) => match condition.clone().into_expr() {
                    Ok(expr) => expr,
                    Err(_) => return Vec::new(),
                },
            };
            return self.read(self.dtypes_where_it_stands(&expr));
        }
        let Built::Expr(expr) = state else {
            return Vec::new();
        };
        if self.struct_body.is_some() {
            return self.read(self.in_a_struct_body(expr));
        }
        let Some(scope) = self
            .element
            .as_ref()
            .filter(|scope| !scope.holds_no_values())
        else {
            return self.read(None);
        };
        let found = scope.dtypes_of(expr);
        if found.iter().any(Option::is_none) {
            let _ = self.read(None);
        }
        found.into_iter().flatten().collect()
    }

    /// `found`, the dtypes looked up of the part being built, and none where they were not: in a
    /// step with a part that the walk did not judge, the first such part is kept, by which the
    /// run refuses the step.
    fn read(&self, found: Option<Vec<DataType>>) -> Vec<DataType> {
        if found.is_none() && self.blind {
            let _ = self.unread.set(self.path.clone());
        }
        found.unwrap_or_default()
    }

    /// The dtypes of the expressions `argument` holds, when the dtypes are wanted and Polars can
    /// work them out here.
    fn argument_dtypes(&self, argument: &Argument) -> Vec<DataType> {
        match argument {
            Argument::Expression(expr) => self.read(self.dtypes_where_it_stands(expr)),
            Argument::Many(items) => items
                .iter()
                .flat_map(|item| self.argument_dtypes(item))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The grouping whose groups the part being built is evaluated on: where it stands in an
    /// aggregate or a predicate of a group by, and in no body of it.
    fn grouping_here(&self) -> Option<&Grouping> {
        let in_a_group = matches!(
            Context::from_context_positions(&self.positions).map(|context| context.outer()),
            Some(Outer::Aggregate | Outer::Having)
        );
        // A part of a body is not evaluated on the groups.
        let in_a_group = in_a_group && !self.in_a_body_of_elements && self.struct_body.is_none();
        self.grouping.as_ref().filter(|_| in_a_group)
    }

    /// The dtypes of the columns that `expr`, a part of an expression, gives where it stands, by
    /// which a run asks its rules: in a body, over the values of the body's scope; in an aggregate
    /// or a predicate of a group by, over the groups, which leave the keys out of a wildcard, a
    /// pattern and a selector; and otherwise on the table. Each column is named apart, so that two
    /// of one name are looked up. `None` where the dtypes are not wanted or Polars refuses the
    /// part there.
    fn dtypes_where_it_stands(&self, expr: &Expr) -> Option<Vec<DataType>> {
        let probe = self.probe.as_ref()?;
        if self.struct_body.is_some() {
            return self.in_a_struct_body(expr);
        }
        if let Some(dtypes) = self.element.as_ref().and_then(|scope| scope.resolved(expr)) {
            return Some(dtypes);
        }
        // On the table alone, a part of a body over the elements would read other values.
        if self.in_a_body_of_elements {
            return None;
        }
        let Some(grouping) = self.grouping_here() else {
            let mut frame = probe.clone().select([named_apart(expr.clone(), "")]);
            let schema = frame.collect_schema().ok()?;
            return Some(schema.iter_values().cloned().collect());
        };
        // The keys come first in what a group by gives, and no column after them takes the name
        // of one. `implode` gives one value for each group, so the group adds no `List` of its
        // own, and the inner dtype is that of the part.
        let mut keyed = grouping.of(probe.clone())?.agg(Vec::<Expr>::new());
        let keys = keyed.collect_schema().ok()?;
        let longest = keys.iter_names().map(|name| name.len()).max().unwrap_or(0);
        let mut frame = grouping.of(probe.clone())?.agg([named_apart(
            expr.clone().implode(true),
            &"_".repeat(longest + 1),
        )]);
        let schema = frame.collect_schema().ok()?;
        schema
            .iter_values()
            .skip(keys.len())
            .map(|dtype| match dtype {
                DataType::List(inner) => Some((**inner).clone()),
                _ => None,
            })
            .collect()
    }

    /// The dtype `state` has where the report says it, when the dtypes are wanted: what it gives
    /// at its location. In an aggregate or a predicate of a group by that is what it gives for
    /// each group, which is a value for an expression that aggregates and a list of the values
    /// of the group for one that does not; anywhere else it is [`resolve`](Self::resolve)'s.
    fn traced(&self, state: &Built, from_element: bool) -> Option<NativeResolution> {
        let (Some(grouping), Some(probe), false) =
            (self.grouping_here(), &self.probe, from_element)
        else {
            return self.resolve(state, from_element);
        };
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => match condition.clone().into_expr() {
                Ok(expr) => expr,
                Err(_) => return Some(NativeResolution::Unfinished),
            },
        };
        // The keys come first in what a group by gives, and then the aggregates.
        let mut keyed = grouping.of(probe.clone())?.agg(Vec::<Expr>::new());
        let kept = match keyed.collect_schema() {
            Ok(schema) => schema.len(),
            Err(error) => return Some(NativeResolution::Refused(error)),
        };
        // What it is named is of no matter to its dtype, and a key read by it is named as the key
        // is, which Polars refuses as a column named twice.
        let mut frame = grouping
            .of(probe.clone())?
            .agg([expr.name().prefix("traced ")]);
        Some(match frame.collect_schema() {
            Ok(schema) => {
                let mut dtypes: Vec<DataType> = schema
                    .iter()
                    .skip(kept)
                    .map(|(_, dtype)| dtype.clone())
                    .collect();
                if dtypes.len() == 1 {
                    NativeResolution::Dtype(dtypes.remove(0))
                } else {
                    NativeResolution::Several(dtypes)
                }
            }
            Err(error) => NativeResolution::Refused(error),
        })
    }

    /// The dtypes `state`, a part of a body, has over the values of the body's scope, where it
    /// stands in one and Polars resolves it there.
    fn in_the_scope(&self, state: &Built) -> Option<Vec<DataType>> {
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => condition.clone().into_expr().ok()?,
        };
        if self.struct_body.is_some() {
            return self.in_a_struct_body(&expr);
        }
        self.element.as_ref()?.resolved(&expr)
    }

    /// The dtypes `part`, a part of a struct body, has over each `Struct` that the body follows,
    /// one of each column where the call follows several, where the dtype of one is known and
    /// Polars resolves the part over every one. The dtypes over several columns are one set, so a
    /// check can pair the dtype of one column with that of another, and refuse a form that no
    /// column holds.
    fn in_a_struct_body(&self, part: &Expr) -> Option<Vec<DataType>> {
        let structs = self
            .struct_body
            .as_ref()
            .filter(|structs| !structs.is_empty())?;
        let mut dtypes: Vec<DataType> = Vec::new();
        for fields in structs {
            dtypes.extend(ElementScope::over_a_struct(
                self.element.as_ref(),
                self.probe.as_ref()?,
                fields,
                part,
            )?);
        }
        dtypes.dedup();
        Some(dtypes)
    }

    /// The dtype `state` has, when the dtypes are wanted.
    fn resolve(&self, state: &Built, from_element: bool) -> Option<NativeResolution> {
        let probe = self.probe.as_ref()?;
        // In a body over the elements, an expression from `element()` is resolved in the scope as
        // every other part is.
        if from_element && !self.in_a_body_of_elements {
            return Some(NativeResolution::NoContext);
        }
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => match condition.clone().into_expr() {
                Ok(expr) => expr,
                Err(_) => return Some(NativeResolution::Unfinished),
            },
        };
        // A part of a body is what Polars resolves it to over the values of the body's scope,
        // whatever its root is, where Polars does.
        let in_a_body = if self.struct_body.is_some() {
            self.in_a_struct_body(&expr)
        } else {
            self.element
                .as_ref()
                .and_then(|scope| scope.resolved(&expr))
        };
        if let Some(mut dtypes) = in_a_body.filter(|dtypes| !dtypes.is_empty()) {
            return Some(if dtypes.len() == 1 {
                NativeResolution::Dtype(dtypes.remove(0))
            } else {
                NativeResolution::Several(dtypes)
            });
        }
        // What Polars refuses in the body it refuses at the call that holds it, so no part of the
        // body is refused here, and none is asked on the table alone.
        if self.in_a_body_of_elements || self.struct_body.is_some() {
            return Some(NativeResolution::NoContext);
        }
        let mut frame = probe.clone().select([expr]);
        Some(match frame.collect_schema() {
            Ok(schema) => {
                let mut dtypes: Vec<DataType> =
                    schema.iter().map(|(_, dtype)| dtype.clone()).collect();
                if dtypes.len() == 1 {
                    NativeResolution::Dtype(dtypes.remove(0))
                } else {
                    NativeResolution::Several(dtypes)
                }
            }
            Err(error) => NativeResolution::Refused(error),
        })
    }

    /// The refusal for a step Polars refused: by the rule of `json_encode` at the step where the
    /// error is that of its check; at the first method of an expression Polars refused on its own
    /// if there is one, and Polars' reason for that method; at the step otherwise, with Polars'
    /// reason for it.
    fn polars_refusal(&self, error: PolarsError) -> StepRefusal {
        // Where no trace of the call saw the check, as in a pivot's aggregate, the trace of an
        // expression may hold another error, of a context the expression does not stand in.
        if is_of_binary_written_as_json(&error) {
            return StepRefusal::new(
                self.base.clone(),
                RunCause::NotAllowed(allowed::rule_refusal(Rule::JsonEncodeTakesNoBinary)),
            );
        }
        for trace in &self.traces {
            let refused = std::iter::once((Segment::Root, trace.root()))
                .chain(
                    trace
                        .methods()
                        .iter()
                        .enumerate()
                        .map(|(at, method)| (Segment::Method(at), method)),
                )
                .find_map(|(segment, resolution)| match resolution {
                    Resolution::Refused(reason) => Some((segment, reason.clone())),
                    _ => None,
                });
            if let Some((segment, reason)) = refused {
                return StepRefusal::new(
                    trace.location().clone().then(segment),
                    RunCause::SchemaResolution(reason),
                );
            }
        }
        StepRefusal::new(
            self.base.clone(),
            RunCause::SchemaResolution(native_diagnostic(error)),
        )
    }
}

/// The changes a step made, in the order of the columns it gives: the
/// columns of `after` that `before` lacks are added; those `before` has
/// are replaced when `written` names them or their dtype differs.
///
/// `written` is the names of the columns the step writes, by what its
/// arguments say: the names `with_columns` gives its expressions.
fn changed_columns(
    before: &NativeSchema,
    after: &NativeSchema,
    written: &[String],
) -> Vec<ColumnChange> {
    after
        .iter()
        .filter_map(|(name, dtype)| {
            let change = match before.get(name) {
                None => Change::Added,
                Some(was) if was != dtype || written.iter().any(|own| own == name.as_str()) => {
                    Change::Replaced
                }
                Some(_) => return None,
            };
            Some(ColumnChange::new(name.to_string(), change))
        })
        .collect()
}

/// The count of a step that was given `received` rows and gave `given`,
/// with the first values of each column it changed.
fn counted(
    received: usize,
    given: &DataFrame,
    changes: &[ColumnChange],
) -> Result<Counted, PolarsError> {
    let mut first = Vec::with_capacity(changes.len());
    for change in changes {
        first.push(ColumnValues::new(
            change.name().to_owned(),
            first_values_of_column(given.column(change.name())?)?,
        ));
    }
    Ok(Counted::new(received, given.height(), first))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::{DocumentDtype, NamedArgument, TimeZonePolicy};
    use polars::prelude::{NamedFrom, Series, TimeUnit};

    struct Admit<'doc> {
        id: &'doc StepId,
        call: &'doc Call,
        methods: &'doc [Call],
        ordinal: usize,
        on_turn: Option<&'doc dyn Fn()>,
    }

    impl<'doc> DocumentGate<'doc> for Admit<'doc> {
        fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
            if let Some(on_turn) = self.on_turn {
                on_turn();
            }
            Ok(StepDecision::Allow(AllowedStep {
                index: turn.index,
                id: self.id,
                ordinal: self.ordinal,
                call: self.call,
                methods: self.methods,
                unjudged: false,
            }))
        }
    }

    #[test]
    fn admitted_call_structure_and_continuation_faults_stay_distinct() {
        use std::error::Error;

        let engine = InProcessEngine::new();
        let source = engine.frame_from_lazy(DataFrame::empty().lazy());
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let id = StepId::new("selected").unwrap();
        let run = |call, methods, ordinal| {
            execute_native(
                &engine,
                &request,
                &Inputs::new(),
                DocumentMode::SchemaResolution {
                    source: &source,
                    stop: &|| false,
                },
                std::slice::from_ref(&id),
                &mut Admit {
                    id: &id,
                    call,
                    methods,
                    ordinal,
                    on_turn: None,
                },
            )
        };
        let selected = |root, methods| {
            Call::from_parts(
                "LazyFrame.select",
                vec![NamedArgument::new(
                    "exprs",
                    Value::List(vec![Value::Expression(Expression::from_parts(
                        root, methods,
                    ))]),
                )],
            )
        };
        let unknown = selected(
            Root::Call(Call::from_parts("polars.unknown_test_call", Vec::new())),
            Vec::new(),
        );
        let wrong_condition = selected(
            Root::Input("value".to_owned()),
            vec![Call::from_parts("When.then", Vec::new())],
        );
        let wrong_position = Call::from_parts(
            "Expr.is_close",
            vec![NamedArgument::new(
                "not_a_parameter",
                Value::Float(f64::NAN),
            )],
        );
        let malformed_nested = Value::Expression(Expression::from_parts(
            Root::Call(Call::from_parts("polars.unknown_test_call", Vec::new())),
            Vec::new(),
        ));
        let non_finite_sibling = selected(
            Root::Input("value".to_owned()),
            vec![Call::from_parts(
                "Expr.is_close",
                vec![
                    NamedArgument::new("other", malformed_nested),
                    NamedArgument::new("abs_tol", Value::Float(f64::NAN)),
                ],
            )],
        );
        let group = Call::from_parts("LazyFrame.group_by", Vec::new());
        let methods = [
            Call::from_parts("LazyGroupBy.agg", Vec::new()),
            Call::from_parts("LazyGroupBy.having", Vec::new()),
        ];
        for (call, methods, expected) in [
            (
                &unknown,
                &[][..],
                "exprs item 1, the root: there is no entry",
            ),
            (
                &wrong_condition,
                &[][..],
                "exprs item 1, method 1: When.then needs `when`",
            ),
            (
                &wrong_position,
                &[][..],
                "Unknown parameter `not_a_parameter`",
            ),
            (
                &non_finite_sibling,
                &[][..],
                "abs_tol: a float must be finite",
            ),
            (
                &group,
                &methods[..],
                "method 2: LazyGroupBy.having needs a call that groups",
            ),
        ] {
            let result = run(call, methods, 0);
            assert!(
                matches!(
                    &result,
                    Err(QueryError::Rejected(error))
                        if error.source().is_some_and(|source| source.is::<admission::AdmissionError>())
                            && error.to_string().contains(expected)
                ),
                "expected {expected:?}, got {result:?}",
            );
        }
        assert!(matches!(
            run(&unknown, &[], 1),
            Err(QueryError::Engine(error))
                if error.is_invalid_request()
                    && error.to_string().contains("allowed calls do not match the walk turn")
        ));
    }

    #[test]
    fn a_constant_body_of_list_agg_is_refused_before_it_is_built_where_the_walk_lets_it_through() {
        // The gate admits the step without walking it, as a walk that cannot tell a call does. The
        // schema alone is resolved, which evaluates no body.
        let engine = InProcessEngine::new();
        let source = DataFrame::new(
            1,
            vec![Series::new("l".into(), vec![Series::new("".into(), [1_i64, 2])]).into()],
        )
        .unwrap();
        let source = engine.frame_from_lazy(source.lazy());
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let id = StepId::new("selected").unwrap();
        let expression = |root: &str, arguments: Vec<NamedArgument>, methods| {
            Value::Expression(Expression::from_parts(
                Root::Call(Call::from_parts(root.to_owned(), arguments)),
                methods,
            ))
        };
        let aggregated =
            |body: Value| Call::from_parts("Expr.list.agg", vec![NamedArgument::new("expr", body)]);
        let column = vec![NamedArgument::new(
            "name",
            Value::Columns(vec!["l".to_owned()]),
        )];
        let one = || {
            expression(
                "polars.lit",
                vec![NamedArgument::new("value", Value::Integer(1))],
                Vec::new(),
            )
        };
        // Each in a select: the first is one alone, the second a body in a body.
        let nested = expression(
            "polars.element",
            Vec::new(),
            vec![
                Call::from_parts("Expr.implode", Vec::new()),
                aggregated(one()),
            ],
        );
        // Bodies that Polars makes constants after it rewrites a part of them: the sum of
        // `is_null`, `not_` of `not_` and a bound of `is_between` out of the range of a count.
        let zero = || {
            expression(
                "polars.lit",
                vec![NamedArgument::new("value", Value::Integer(0))],
                Vec::new(),
            )
        };
        let at_least_zero = |methods: Vec<Call>| {
            let mut methods = methods;
            methods.push(Call::from_parts(
                "Expr.ge",
                vec![NamedArgument::new("other", zero())],
            ));
            expression("polars.element", Vec::new(), methods)
        };
        let bare = |name: &'static str| Call::from_parts(name, Vec::new());
        let null_sum = at_least_zero(vec![bare("Expr.is_null"), bare("Expr.sum")]);
        let negated_twice =
            at_least_zero(vec![bare("Expr.len"), bare("Expr.not_"), bare("Expr.not_")]);
        let between = expression(
            "polars.element",
            Vec::new(),
            vec![
                bare("Expr.len"),
                Call::from_parts(
                    "Expr.is_between",
                    vec![
                        NamedArgument::new("lower_bound", zero()),
                        NamedArgument::new(
                            "upper_bound",
                            expression(
                                "polars.lit",
                                vec![NamedArgument::new("value", Value::Integer(5_000_000_000))],
                                Vec::new(),
                            ),
                        ),
                    ],
                ),
            ],
        );
        // A body that the judge refuses and Polars evaluates for each sub-list: the refusal is the
        // judge's alone.
        let sorted = expression(
            "polars.lit",
            vec![NamedArgument::new("value", Value::Integer(1))],
            vec![bare("Expr.sort")],
        );
        for body in [sorted, one(), nested, null_sum, negated_twice, between] {
            let call = Call::from_parts(
                "LazyFrame.select",
                vec![NamedArgument::new(
                    "exprs",
                    Value::List(vec![expression(
                        "polars.col",
                        column.clone(),
                        vec![aggregated(body)],
                    )]),
                )],
            );
            let execution = execute_native(
                &engine,
                &request,
                &Inputs::new(),
                DocumentMode::SchemaResolution {
                    source: &source,
                    stop: &|| false,
                },
                std::slice::from_ref(&id),
                &mut Admit {
                    id: &id,
                    call: &call,
                    methods: &[],
                    ordinal: 0,
                    on_turn: None,
                },
            )
            .unwrap()
            .unwrap();
            let outcome = format!("{:?}", execution);
            assert!(
                outcome.contains("NotAllowed") && outcome.contains("AggregatedBodyIsNoConstant"),
                "{outcome}"
            );
        }
    }

    thread_local! {
        pub(super) static PAST_THE_JUDGE: std::cell::Cell<bool> =
            const { std::cell::Cell::new(false) };
    }

    /// The outcome of resolving the schema of the one step that makes `call` and `methods`, past
    /// the judge of the written body: the check of the plan alone answers. No body is evaluated.
    fn resolved_past_the_judge(call: &Call, methods: &[Call]) -> String {
        resolved(call, methods, true)
    }

    /// The outcome of resolving the schema of the one step that makes `call` and `methods` on a
    /// table of the lists `l`, the moments `t`, the keys `k` and the arrays `v`.
    fn resolved(call: &Call, methods: &[Call], past_the_judge: bool) -> String {
        let engine = InProcessEngine::new();
        let column = |name: &str, values: [Series; 2]| Series::new(name.into(), values).into();
        let lists = || {
            [
                Series::new("".into(), [1_i64, 2]),
                Series::new("".into(), [3_i64]),
            ]
        };
        let moments = lists().map(|values| {
            values
                .cast(&DataType::Datetime(TimeUnit::Nanoseconds, None))
                .expect("moments")
        });
        let source = DataFrame::new(
            2,
            vec![
                column("l", lists()),
                column("t", moments),
                Series::new("k".into(), [1_i64, 2]).into(),
                Series::new(
                    "v".into(),
                    [
                        Series::new("".into(), [1_i64, 2]),
                        Series::new("".into(), [3_i64, 4]),
                    ],
                )
                .cast(&DataType::Array(Box::new(DataType::Int64), 2))
                .expect("arrays of width 2")
                .into(),
            ],
        )
        .unwrap();
        let source = engine.frame_from_lazy(source.lazy());
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let id = StepId::new("selected").unwrap();
        PAST_THE_JUDGE.set(past_the_judge);
        let execution = execute_native(
            &engine,
            &request,
            &Inputs::new(),
            DocumentMode::SchemaResolution {
                source: &source,
                stop: &|| false,
            },
            std::slice::from_ref(&id),
            &mut Admit {
                id: &id,
                call,
                methods,
                ordinal: 0,
                on_turn: None,
            },
        );
        PAST_THE_JUDGE.set(false);
        format!("{:?}", execution.unwrap().unwrap())
    }

    fn call_of(entry: &str, arguments: Vec<(&str, Value)>) -> Call {
        let arguments = arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value))
            .collect();
        Call::from_parts(entry.to_owned(), arguments)
    }

    fn expression_of(root: &str, arguments: Vec<(&str, Value)>, methods: Vec<Call>) -> Value {
        Value::Expression(Expression::from_parts(
            Root::Call(call_of(root, arguments)),
            methods,
        ))
    }

    /// The literal of `value`, given the dtype `word` where it is one.
    fn literal_of(value: Value, word: Option<&str>) -> Value {
        let mut arguments = vec![("value", value)];
        if let Some(word) = word {
            let dtype = DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype");
            arguments.push(("dtype", Value::Dtype(dtype)));
        }
        expression_of("polars.lit", arguments, Vec::new())
    }

    /// `list.agg` of `body` after the column `name`, followed by `is_null`: Polars simplifies the
    /// body of a call that the root of an expression is given once more than that of the root.
    fn aggregated(name: &str, body: Value) -> Value {
        expression_of(
            "polars.col",
            vec![("name", Value::Columns(vec![name.to_owned()]))],
            vec![
                call_of("Expr.list.agg", vec![("expr", body)]),
                call_of("Expr.is_null", Vec::new()),
            ],
        )
    }

    fn select_of(expression: Value) -> Call {
        call_of(
            "LazyFrame.select",
            vec![("exprs", Value::List(vec![expression]))],
        )
    }

    /// The call of `entry`, an array method, with `body` and with `as_list` where it is given,
    /// after the column `v`, selected.
    fn array_call(entry: &str, body: Value, as_list: Option<bool>) -> Call {
        let mut arguments = vec![("expr", body)];
        if let Some(as_list) = as_list {
            arguments.push(("as_list", Value::Boolean(Some(as_list))));
        }
        let column = vec![("name", Value::Columns(vec!["v".to_owned()]))];
        select_of(expression_of(
            "polars.col",
            column,
            vec![call_of(entry, arguments)],
        ))
    }

    #[test]
    fn a_constant_body_of_an_array_method_is_refused_by_the_judge_and_by_the_plan() {
        let one = || literal_of(Value::Integer(1), None);
        // Polars takes the key of one value out as it optimizes the plan.
        let sorted = || {
            let by = expression_of(
                "polars.element",
                Vec::new(),
                vec![call_of("Expr.sum", Vec::new())],
            );
            expression_of(
                "polars.lit",
                vec![("value", Value::Integer(1))],
                vec![call_of("Expr.sort_by", vec![("by", Value::List(vec![by]))])],
            )
        };
        for past_the_judge in [false, true] {
            for body in [one(), sorted()] {
                for call in [
                    array_call("Expr.arr.agg", body.clone(), None),
                    array_call("Expr.arr.eval", body.clone(), Some(true)),
                ] {
                    let outcome = resolved(&call, &[], past_the_judge);
                    assert!(
                        outcome.contains("NotAllowed")
                            && outcome.contains("AggregatedBodyIsNoConstant"),
                        "{past_the_judge}: {outcome}"
                    );
                }
            }
        }
        // A body of the elements is taken, and one that `arr.eval` without `as_list` takes for a
        // column is neither judged nor found.
        let element = || expression_of("polars.element", Vec::new(), Vec::new());
        for call in [
            array_call("Expr.arr.agg", element(), None),
            array_call("Expr.arr.eval", element(), Some(true)),
            array_call("Expr.arr.eval", element(), None),
        ] {
            let outcome = resolved(&call, &[], false);
            assert!(!outcome.contains("NotAllowed"), "{outcome}");
        }
    }

    /// `cumulative_eval(body)`, with `min_samples` where it is given, after `before` of the column
    /// `k`.
    fn accumulated(before: Vec<Call>, body: Value, min_samples: Option<i64>) -> Value {
        let mut arguments = vec![("expr", body)];
        if let Some(samples) = min_samples {
            arguments.push(("min_samples", Value::Integer(samples)));
        }
        let mut methods = before;
        methods.push(call_of("Expr.cumulative_eval", arguments));
        let column = vec![("name", Value::Columns(vec!["k".to_owned()]))];
        expression_of("polars.col", column, methods)
    }

    #[test]
    fn a_constant_body_of_cumulative_eval_is_refused_by_the_plan_of_its_step() {
        let element = |method: &'static str| {
            expression_of(
                "polars.element",
                Vec::new(),
                vec![call_of(method, Vec::new())],
            )
        };
        let constant = || literal_of(Value::Integer(1), None);
        // The judge of the builder is passed, so that the check of the plan alone answers. The
        // schema is resolved, and nothing is evaluated.
        for (body, min_samples, refused) in [
            (constant(), Some(0), true),
            (constant(), None, false),
            (element("Expr.last"), Some(0), false),
        ] {
            let call = select_of(accumulated(Vec::new(), body, min_samples));
            let outcome = resolved_past_the_judge(&call, &[]);
            assert_eq!(
                outcome.contains("AggregatedBodyIsNoConstant"),
                refused,
                "{min_samples:?}: {outcome}"
            );
        }
    }

    #[test]
    fn a_scalar_before_cumulative_eval_is_refused_in_a_group_by_the_plan_of_its_step() {
        let summed = || {
            expression_of(
                "polars.element",
                Vec::new(),
                vec![call_of("Expr.sum", Vec::new())],
            )
        };
        let first = || vec![call_of("Expr.first", Vec::new())];
        let by = call_of(
            "LazyFrame.group_by",
            vec![(
                "by",
                Value::List(vec![expression_of(
                    "polars.col",
                    vec![("name", Value::Columns(vec!["k".to_owned()]))],
                    Vec::new(),
                )]),
            )],
        );
        // The schema is resolved, and nothing is evaluated.
        // The column of the aggregate takes another name than the key.
        let named = |item: Value| {
            let Value::Expression(expression) = item else {
                unreachable!()
            };
            let mut methods = expression.methods().to_vec();
            methods.push(call_of(
                "Expr.alias",
                vec![("name", Value::String("r".to_owned()))],
            ));
            Value::Expression(Expression::from_parts(expression.root().clone(), methods))
        };
        for (before, refused) in [(first(), true), (Vec::new(), false)] {
            let agg = call_of(
                "LazyGroupBy.agg",
                vec![(
                    "aggs",
                    Value::List(vec![named(accumulated(before, summed(), None))]),
                )],
            );
            let outcome = resolved(&by, std::slice::from_ref(&agg), false);
            assert!(
                !outcome.contains("SchemaResolution(EngineError"),
                "{outcome}"
            );
            assert_eq!(
                outcome.contains("CumulativeEvalFollowsNoScalarInAGroup"),
                refused,
                "{outcome}"
            );
        }
        let selected = select_of(accumulated(first(), summed(), None));
        let outcome = resolved(&selected, &[], false);
        assert!(!outcome.contains("NotAllowed"), "{outcome}");
    }

    #[test]
    fn a_constant_body_that_the_judge_would_miss_is_refused_by_the_plan_of_its_step() {
        let element = |methods: Vec<Call>| expression_of("polars.element", Vec::new(), methods);
        let bare = |name: &'static str| call_of(name, Vec::new());
        let compared = |name: &'static str, other: Value| call_of(name, vec![("other", other)]);
        let zero = || literal_of(Value::Integer(0), None);
        let between = |low: Value, high: Value| {
            call_of(
                "Expr.is_between",
                vec![("lower_bound", low), ("upper_bound", high)],
            )
        };
        let small = |methods: Vec<Call>| {
            let dtype = DocumentDtype::parse("Int8", TimeZonePolicy::Validate).expect("a dtype");
            expression_of(
                "polars.lit",
                vec![("value", Value::Integer(0)), ("dtype", Value::Dtype(dtype))],
                methods,
            )
        };
        // A key of one value only orders a value: Polars takes it out as it optimizes the plan.
        let sorted = |key: Value| {
            expression_of(
                "polars.lit",
                vec![("value", Value::Integer(1))],
                vec![call_of(
                    "Expr.sort_by",
                    vec![("by", Value::List(vec![key]))],
                )],
            )
        };
        let max = || element(vec![bare("Expr.max")]);
        let length = || element(vec![bare("Expr.len")]);
        let bodies = [
            ("a literal", "l", zero()),
            (
                "the sum of is_null compared with 0",
                "l",
                element(vec![
                    bare("Expr.is_null"),
                    bare("Expr.sum"),
                    compared("Expr.ge", zero()),
                ]),
            ),
            (
                "not of not of a count",
                "l",
                element(vec![
                    bare("Expr.len"),
                    bare("Expr.not_"),
                    bare("Expr.not_"),
                    compared("Expr.ge", zero()),
                ]),
            ),
            (
                "a bound of a count out of its range",
                "l",
                element(vec![
                    bare("Expr.len"),
                    between(zero(), literal_of(Value::Integer(5_000_000_000), None)),
                ]),
            ),
            (
                "a bound that drops the other",
                "l",
                small(vec![between(max(), literal_of(Value::Integer(-200), None))]),
            ),
            (
                "a fraction of an integer dtype",
                "l",
                element(vec![
                    bare("Expr.len"),
                    compared("Expr.ge", literal_of(Value::Float(0.5), Some("Int64"))),
                ]),
            ),
            (
                "a date past the range of nanoseconds",
                "t",
                element(vec![
                    bare("Expr.max"),
                    compared(
                        "Expr.ge",
                        literal_of(Value::Integer(2_932_896), Some("Date")),
                    ),
                ]),
            ),
            (
                "a UInt128 above the range of Int128",
                "l",
                element(vec![
                    bare("Expr.max"),
                    compared(
                        "Expr.eq",
                        literal_of(
                            Value::String("170141183460469231731687303715884105728".to_owned()),
                            Some("UInt128"),
                        ),
                    ),
                ]),
            ),
            (
                "a count of the elements in a body in the body",
                "l",
                element(vec![
                    bare("Expr.implode"),
                    call_of(
                        "Expr.list.agg",
                        vec![("expr", {
                            let Value::Expression(body) = length() else {
                                unreachable!()
                            };
                            let mut methods = body.methods().to_vec();
                            methods.push(compared("Expr.ge", zero()));
                            Value::Expression(Expression::from_parts(body.root().clone(), methods))
                        })],
                    ),
                ]),
            ),
            (
                "a literal sorted by a sum",
                "l",
                sorted(element(vec![bare("Expr.sum")])),
            ),
            (
                "a literal sorted by the count of the rows",
                "l",
                sorted(expression_of("polars.len", Vec::new(), Vec::new())),
            ),
            ("a literal sorted by a literal", "l", sorted(zero())),
        ];
        for (name, column, body) in bodies {
            let outcome = resolved_past_the_judge(&select_of(aggregated(column, body)), &[]);
            assert!(
                outcome.contains("NotAllowed") && outcome.contains("AggregatedBodyIsNoConstant"),
                "{name}: {outcome}"
            );
        }
        // A step that groups, whose aggregate holds the body.
        let by = call_of(
            "LazyFrame.group_by",
            vec![(
                "by",
                Value::List(vec![expression_of(
                    "polars.col",
                    vec![("name", Value::Columns(vec!["k".to_owned()]))],
                    Vec::new(),
                )]),
            )],
        );
        let agg = call_of(
            "LazyGroupBy.agg",
            vec![("aggs", Value::List(vec![aggregated("l", zero())]))],
        );
        let outcome = resolved_past_the_judge(&by, std::slice::from_ref(&agg));
        assert!(
            outcome.contains("AggregatedBodyIsNoConstant") && outcome.contains("Method(0)"),
            "{outcome}"
        );
        // A body that Polars evaluates for each sub-list is taken past the judge too.
        let summed = element(vec![bare("Expr.sum")]);
        let outcome = resolved_past_the_judge(&select_of(aggregated("l", summed)), &[]);
        assert!(!outcome.contains("NotAllowed"), "{outcome}");
    }

    #[test]
    fn cancellation_during_the_gate_takes_precedence_over_admission() {
        let engine = InProcessEngine::new();
        let source = engine.frame_from_lazy(DataFrame::empty().lazy());
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let id = StepId::new("selected").unwrap();
        let call = Call::from_parts("polars.unknown_test_call", Vec::new());
        let result = execute_native(
            &engine,
            &request,
            &Inputs::new(),
            DocumentMode::SchemaResolution {
                source: &source,
                stop: &|| false,
            },
            std::slice::from_ref(&id),
            &mut Admit {
                id: &id,
                call: &call,
                methods: &[],
                ordinal: 0,
                on_turn: Some(&|| request.cancel()),
            },
        );
        assert!(
            matches!(&result, Err(QueryError::Engine(error)) if error.is_cancelled()),
            "{result:?}"
        );
    }

    #[test]
    fn document_handles_are_rejected_before_reading_the_source_schema() {
        use std::error::Error;

        use dageist_engine_contract::HandleError;

        let engine = InProcessEngine::new();
        let other = InProcessEngine::new();
        let source = DataFrame::empty().lazy().map(
            Ok,
            Default::default(),
            Some(Arc::new(|_: &NativeSchema| {
                panic!("a rejected handle must not reach source schema planning")
            })),
            Some("test document source"),
        );
        let foreign = other.frame_from_lazy(source.clone());
        let local = engine.frame_from_lazy(source);
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let id = StepId::new("head").unwrap();
        let call = Call::from_parts("LazyFrame.head", Vec::new());
        let mut connected = Inputs::new();
        connected.add_frame("foreign", "Other", &foreign).unwrap();
        for (source, inputs) in [(&foreign, &Inputs::new()), (&local, &connected)] {
            assert!(matches!(
                execute_native(
                    &engine,
                    &request,
                    inputs,
                    DocumentMode::SchemaResolution { source, stop: &|| false },
                    std::slice::from_ref(&id),
                    &mut Admit { id: &id, call: &call, methods: &[], ordinal: 0, on_turn: None },
                ),
                Err(QueryError::Rejected(error))
                    if error.source().and_then(|source| source.downcast_ref::<HandleError>())
                        == Some(&HandleError::ForeignOwner)
            ));
        }
    }

    #[test]
    fn counted_builder_queries_distinguish_rejections_from_cancellation() {
        let expression = |root, methods| Value::Expression(Expression::from_parts(root, methods));
        let literal = |string: &str| {
            expression(
                Root::Call(Call::from_parts(
                    "polars.lit",
                    vec![NamedArgument::new(
                        "value",
                        Value::String(string.to_owned()),
                    )],
                )),
                Vec::new(),
            )
        };
        let methods = [
            Call::from_parts(
                "Expr.str.split",
                vec![
                    NamedArgument::new("by", literal("(")),
                    NamedArgument::new("literal", Value::Boolean(Some(false))),
                ],
            ),
            Call::from_parts(
                "Expr.dt.offset_by",
                vec![NamedArgument::new("by", literal("bad"))],
            ),
        ];
        let engine = InProcessEngine::new();
        crate::startup::ensure();
        for (at, method) in methods.into_iter().enumerate() {
            let id = StepId::new("select").unwrap();
            let call = Call::from_parts(
                "LazyFrame.select",
                vec![NamedArgument::new(
                    "exprs",
                    Value::List(vec![expression(
                        Root::Call(Call::from_parts(
                            "polars.col",
                            vec![NamedArgument::new(
                                "name",
                                Value::Columns(vec!["a".to_owned()]),
                            )],
                        )),
                        vec![method],
                    )]),
                )],
            );
            let frame = DataFrame::empty();
            let allowed = AllowedStep {
                index: 0,
                id: &id,
                ordinal: 0,
                call: &call,
                methods: &[],
                unjudged: false,
            };
            let run = |request: &RequestContext| {
                run_step(
                    &engine,
                    &allowed,
                    &Inputs::new(),
                    frame.clone().lazy(),
                    frame.schema(),
                    RunMode::Counted(QuestionContext::new(&engine, request)),
                )
            };

            let ordinary = RequestContext::within(std::time::Duration::from_secs(60));
            let Ok(built) = run(&ordinary) else {
                panic!("an authored rejection is a step result");
            };
            let Err(refusal) = built.result else {
                panic!("Polars refuses the authored pattern or duration");
            };
            assert_eq!(
                refusal.location().path(),
                [
                    Segment::Parameter("exprs".to_owned()),
                    Segment::Item(0),
                    Segment::Method(0),
                    Segment::Parameter("by".to_owned()),
                ]
            );
            match (at, refusal.cause()) {
                (0, RunCause::Build(BuildError::NotAPattern { .. }))
                | (1, RunCause::Build(BuildError::NotADuration { .. })) => {}
                _ => panic!("unexpected refusal: {refusal}"),
            }

            let stopped = RequestContext::within(std::time::Duration::from_secs(60));
            stopped.cancel();
            let Err(error) = run(&stopped) else {
                panic!("a cancelled query is an engine error");
            };
            assert!(error.is_cancelled());
        }
    }

    /// An execution that keeps no trace of dtypes, as that of a preview's counted rows does,
    /// refuses the index and the durations of `Expr.rolling` on the dtype of the index in the
    /// table that the expression reads, wherever the call stands.
    #[test]
    fn counted_builder_holds_the_index_and_durations_of_rolling_to_the_table_read() {
        let value = |name: &str, value: Value| NamedArgument::new(name, value);
        let column = |name: &str| Value::Columns(vec![name.to_owned()]);
        let summed_at = |name: &str, index: &str, period: &str, offset: Option<&str>| {
            let mut given = vec![
                value("index_column", column(index)),
                value("period", Value::Duration(period.to_owned())),
            ];
            if let Some(offset) = offset {
                given.push(value("offset", Value::Duration(offset.to_owned())));
            }
            Value::Expression(Expression::from_parts(
                Root::Call(Call::from_parts(
                    "polars.col",
                    vec![value("name", column(name))],
                )),
                vec![
                    Call::from_parts("Expr.sum", Vec::new()),
                    Call::from_parts("Expr.rolling", given),
                ],
            ))
        };
        let summed = |name: &str, index: &str, period: &str| summed_at(name, index, period, None);
        let read = |name: &str| {
            Value::Expression(Expression::from_parts(
                Root::Call(Call::from_parts(
                    "polars.col",
                    vec![value("name", column(name))],
                )),
                Vec::new(),
            ))
        };
        let engine = InProcessEngine::new();
        crate::startup::ensure();
        let id = StepId::new("step").unwrap();
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let working = polars::df!("t" => [0_i64], "s" => ["a"], "v" => [1_i64]).expect("a table");
        let mut inputs = Inputs::new();
        // The other table holds an integer `s`, where the working table holds a string.
        let other = polars::df!("k" => [1_i64], "s" => [0_i64]).expect("a table");
        inputs
            .add_frame("other", "Other", &engine.frame_from_lazy(other.lazy()))
            .expect("a table");
        let run_with = |call: Call, methods: Vec<Call>| {
            let allowed = AllowedStep {
                index: 0,
                id: &id,
                ordinal: 0,
                call: &call,
                methods: &methods,
                unjudged: false,
            };
            let Ok(built) = run_step(
                &engine,
                &allowed,
                &inputs,
                working.clone().lazy(),
                working.schema(),
                RunMode::Counted(QuestionContext::new(&engine, &request)),
            ) else {
                panic!("an authored rejection is a step result");
            };
            built.result.err().map(|refusal| {
                let parameter = refusal
                    .location()
                    .path()
                    .iter()
                    .rev()
                    .find_map(|segment| match segment {
                        Segment::Parameter(name) => Some(name.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{refusal}"));
                let cause = match refusal.cause() {
                    RunCause::NotAllowed(refused) => format!("{:?}", refused.source()),
                    RunCause::Build(BuildError::NotADuration { .. }) => "duration".to_owned(),
                    other => panic!("{other}"),
                };
                (parameter, cause)
            })
        };
        let run = |call: Call| run_with(call, Vec::new());
        let select = |name: &str, index: &str, period: &str| {
            run(Call::from_parts(
                "LazyFrame.select",
                vec![value(
                    "exprs",
                    Value::List(vec![summed(name, index, period)]),
                )],
            ))
        };
        let refused = |parameter: &str, cause: &str| Some((parameter.to_owned(), cause.to_owned()));
        // A count of integers is what an integer index takes.
        assert_eq!(select("v", "t", "2i"), None);
        assert_eq!(select("v", "t", "-1i"), refused("period", "duration"));
        assert_eq!(select("v", "t", "1d"), refused("period", "duration"));
        assert_eq!(
            select("v", "s", "2i"),
            refused("index_column", "Rule(WindowIndexIsADateOrInteger)")
        );
        assert_eq!(
            select("v", "z", "2i"),
            refused("index_column", "Rule(WindowIndexIsAColumn)")
        );
        assert_eq!(
            run(Call::from_parts(
                "LazyFrame.select",
                vec![value(
                    "exprs",
                    Value::List(vec![summed_at("v", "t", "2i", Some("1d"))]),
                )],
            )),
            refused("offset", "duration")
        );
        // A predicate of `join_where` reads both tables: `k`, a column of the second one alone, is
        // an index there, and what `rolling` gives of it is no elementwise predicate.
        let predicate = {
            let Value::Expression(summed) = summed("v", "k", "2i") else {
                panic!("an expression");
            };
            let mut methods = summed.methods().to_vec();
            methods.push(Call::from_parts("Expr.is_null", Vec::new()));
            Value::Expression(Expression::from_parts(summed.root().clone(), methods))
        };
        assert_eq!(
            run(Call::from_parts(
                "LazyFrame.join_where",
                vec![
                    value("other", Value::Table("other".to_owned())),
                    value("predicates", Value::List(vec![predicate])),
                ],
            )),
            refused("predicates", "Rule(JoinWherePredicateIsElementwise)")
        );
        // In a window, in an aggregation and in an operand, the call is held to the table of the
        // step as well.
        let over = |expression: Value| {
            let Value::Expression(expression) = expression else {
                panic!("an expression");
            };
            let mut methods = expression.methods().to_vec();
            methods.push(Call::from_parts(
                "Expr.over",
                vec![value("partition_by", Value::List(vec![read("s")]))],
            ));
            Value::Expression(Expression::from_parts(expression.root().clone(), methods))
        };
        let added = |expression: Value| {
            let Value::Expression(operand) = read("v") else {
                panic!("an expression");
            };
            Value::Expression(Expression::from_parts(
                operand.root().clone(),
                vec![Call::from_parts(
                    "Expr.add",
                    vec![value("other", expression)],
                )],
            ))
        };
        let in_each = |index: &str, period: &str| {
            let selected = |expression: Value| {
                run(Call::from_parts(
                    "LazyFrame.select",
                    vec![value("exprs", Value::List(vec![expression]))],
                ))
            };
            let aggregated = run_with(
                Call::from_parts(
                    "LazyFrame.group_by",
                    vec![value("by", Value::List(vec![read("s")]))],
                ),
                vec![Call::from_parts(
                    "LazyGroupBy.agg",
                    vec![value("aggs", Value::List(vec![summed("v", index, period)]))],
                )],
            );
            [
                selected(over(summed("v", index, period))),
                selected(added(summed("v", index, period))),
                aggregated,
            ]
        };
        assert_eq!(in_each("t", "2i"), [None, None, None]);
        let negative = refused("period", "duration");
        assert_eq!(
            in_each("t", "-1i"),
            [negative.clone(), negative.clone(), negative]
        );
        let of_a_string = refused("index_column", "Rule(WindowIndexIsADateOrInteger)");
        assert_eq!(
            in_each("s", "2i"),
            [of_a_string.clone(), of_a_string.clone(), of_a_string]
        );
        // `right_on` reads the other table, where `s` is an integer. A join's key is elementwise,
        // as a sum of what `rolling` gives is.
        let summed_again = |key: Value| {
            let Value::Expression(key) = key else {
                panic!("an expression");
            };
            let mut methods = key.methods().to_vec();
            methods.push(Call::from_parts("Expr.sum", Vec::new()));
            Value::Expression(Expression::from_parts(key.root().clone(), methods))
        };
        let join = run(Call::from_parts(
            "LazyFrame.join",
            vec![
                value("other", Value::Table("other".to_owned())),
                value(
                    "left_on",
                    Value::List(vec![summed_again(summed("v", "t", "2i"))]),
                ),
                value(
                    "right_on",
                    Value::List(vec![summed_again(summed("k", "s", "2i"))]),
                ),
            ],
        ));
        assert_eq!(join, None);
    }
}
