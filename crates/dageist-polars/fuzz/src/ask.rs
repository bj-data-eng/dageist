//! Asks Polars about a step directly, without the step engine.
//!
//! The step engine does not execute a step whose walk is refused: it reports the walk's refusal and
//! neither resolves the step's schema nor collects it. A test that checks the tables against what
//! Polars does with a step the tables refuse needs Polars' own answer, or it could never find a
//! table that is stricter than Polars. So the step is built here, through the catalogue's own
//! build functions and without any of the engine's refusals, and Polars is asked for its schema
//! and for its rows.
//!
//! What the step engine adds to Polars' answer is not asked here: its own refusals of what Polars
//! panics on, except that `element` stands only in a pivot's aggregate, which Polars panics on
//! everywhere else, and the names of the columns a step writes. A pattern literal and a duration
//! literal are asked of Polars before the step is built, as the engine asks them, for Polars
//! refuses them only at execution, or panics. A step that holds a hole cannot be asked.
//!
//! Polars panics on some of what the tables refuse, and a panic that reaches the caller is
//! Polars' answer: the callers run these under `catch_unwind`. A panic on a thread of Polars' own
//! does not reach it.

use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::entry_of;
use dageist_catalog::allowed::{Context, ContextPosition, Representative};
use dageist_catalog::call::{JOIN_WHERE, join_where_suffix};
use dageist_catalog::{Body, DefaultValue, EntryKind, Kind, Parameter};
use dageist_editor::allowed;
use dageist_editor::document::{Step, WalkedExpression};
use dageist_engine_contract::polars::{DurationUse, PatternError, TemporalDtype};
use dageist_engine_contract::{BuildError, EngineError};
use dageist_engine_contract::{Call, Expression, Location, Root, Rule, Segment, Value};
use dageist_polars::catalog::{
    Argument, Arguments, Build, Conditional, ElementScope, any_datetime, builder, check_duration,
    columns_of_a_join_where, counted_key, list_lookup,
};
use dageist_polars::polars_types::{from_polars_dtype, try_to_polars_dtype};
use polars::lazy::frame::LazyGroupBy;
use polars::prelude::{
    DataFrame, DataType, Engine, Expr, IdxSize, IntoLazy, LazyFrame, LiteralValue, PolarsError,
    SchemaRef, lit,
};
use polars_core::query_result::QueryResult;

fn check_pattern(text: &str) -> Result<(), PatternError> {
    lit("")
        .str()
        .extract_groups(text)
        .map(drop)
        .map_err(|error| PatternError::new(error.to_string()))
}

/// What is connected to the step, by name: its tables, and the values and lists that can be the
/// root of an expression, as the literals they are.
#[derive(Clone, Copy)]
pub struct Connected<'a> {
    tables: &'a dyn Fn(&str) -> Option<LazyFrame>,
    literals: &'a dyn Fn(&str) -> Option<Expr>,
}

impl<'a> Connected<'a> {
    /// The connected tables, and no value or list.
    pub fn tables(tables: &'a dyn Fn(&str) -> Option<LazyFrame>) -> Self {
        Self {
            tables,
            literals: &|_| None,
        }
    }

    /// The connected tables, values and lists.
    pub fn new(
        tables: &'a dyn Fn(&str) -> Option<LazyFrame>,
        literals: &'a dyn Fn(&str) -> Option<Expr>,
    ) -> Self {
        Self { tables, literals }
    }
}

/// What a connected name holds, read for its size.
pub(crate) enum Named {
    Table(DataFrame),
    List(polars::prelude::Series),
}

impl Connected<'_> {
    /// What the name `name` is connected as: a table, or the one value or list that a literal
    /// makes. `None` where no table, value or list is connected as it, or Polars cannot give what
    /// it is.
    pub(crate) fn named(&self, name: &str) -> Option<Named> {
        if let Some(table) = (self.tables)(name) {
            return table.collect().ok().map(Named::Table);
        }
        let literal = (self.literals)(name)?;
        let frame = DataFrame::empty().lazy().select([literal]).collect().ok()?;
        let column = frame.columns().first()?;
        Some(Named::List(column.as_materialized_series().clone()))
    }
}

type Tables<'a> = Connected<'a>;

/// Whether `value` is a connected list with no method, of which `built` is the `Series` literal.
fn is_a_list_alone(value: &Value, built: &Expr) -> bool {
    matches!(
        value,
        Value::Expression(expression)
            if expression.methods().is_empty() && matches!(expression.root(), Root::Input(_))
    ) && matches!(built, Expr::Literal(LiteralValue::Series(_)))
}

/// What an expression has, up to one of its methods, as Polars resolves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// A single column of this dtype, its name as the tables write it, and the class it is of.
    Dtype(DataType, String, Option<Representative>),
    /// More than one column, a condition that is not finished, or a part of a body from
    /// `element()` that Polars gives no one dtype over the values of its scope.
    Unsaid,
    /// Polars refuses the expression up to here, in these words.
    Refused(String),
}

impl Said {
    fn of_dtype(dtype: &DataType) -> Self {
        let neutral = from_polars_dtype(dtype);
        Self::Dtype(
            dtype.clone(),
            dageist_catalog::allowed::dtype_name(&neutral),
            Representative::of(&neutral),
        )
    }
}

/// What Polars said of an expression of the step: where it is, and what it had after its root
/// and after each method whose dtype Polars could resolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Traced {
    pub location: Location,
    pub root: Said,
    pub methods: Vec<Said>,
    /// The names of the columns the expression gives after its root, as Polars resolves its
    /// schema: `None` where it is asked in the groups of a group by, where a name that the
    /// keys hold is not the expression's, or from `element()`, which gives no schema of its
    /// own.
    pub root_output_names: Option<Vec<String>>,
    /// The same after each method, in the order of `methods`.
    pub method_output_names: Vec<Option<Vec<String>>>,
    /// Whether the root of the expression is `element()`. Its dtypes are then those its scope
    /// gives, and the step engine reports none.
    pub from_element: bool,
}

/// Where Polars refused the step, and its words, the first line of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub location: Location,
    pub reason: String,
    /// Whether the catalogue refused to build the step, and Polars was not asked: a value that
    /// does not cast to the dtype it is given, a pattern that is no pattern.
    pub at_build: bool,
}

/// What Polars did at the schema resolution of the step.
#[derive(Debug, Clone)]
pub struct Resolved {
    /// The schema of the table the step gives, or why Polars refused to work it out.
    pub schema: Result<SchemaRef, Refused>,
    /// The expressions of the step, those inside another expression's arguments first.
    pub traces: Vec<Traced>,
}

/// Runs `ask`, a question put to Polars about `step`, and fails the test with what Polars said, and
/// the step it was asked of, where it panics: a test that asks Polars of a step the tables refuse
/// meets what Polars panics on, which is then a failure of the test and no unwinding through it.
///
/// # Panics
///
/// When Polars panics in `ask`.
pub fn guarded<T>(step: &Step, ask: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(ask)).unwrap_or_else(|payload| {
        let said = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "something that is no message".to_owned());
        panic!(
            "Polars panicked when it was asked of the step {:?} of {}: {}",
            step.id().as_str(),
            step.call().entry_id(),
            first_line(&said)
        )
    })
}

/// The first line of `text`, as the step engine's reports are read.
pub fn first_line(text: &str) -> String {
    text.split("\n\n")
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The expression `step` holds at `location`, the way down from the step to the expression: the
/// arguments of its call, or of a call that follows it, and the items of the lists and the
/// expressions that they hold.
pub fn expression_at<'a>(step: &'a Step, location: &Location) -> Option<&'a Expression> {
    enum Entered<'a> {
        Call(&'a Call),
        Value(&'a Value),
        Expression(&'a Expression),
    }
    fn enter(value: &Value) -> Entered<'_> {
        match value {
            Value::Expression(expression) => Entered::Expression(expression),
            other => Entered::Value(other),
        }
    }
    let mut node = Entered::Call(step.call());
    for (at, segment) in location.path().iter().enumerate() {
        node = match (node, segment) {
            (Entered::Call(call), Segment::Parameter(name)) => enter(call.argument(name)?),
            (Entered::Call(_), Segment::Method(method)) if at == 0 => {
                Entered::Call(step.methods().get(*method)?)
            }
            (Entered::Value(Value::List(items)), Segment::Item(item)) => enter(items.get(*item)?),
            (Entered::Value(Value::Pairs(pairs)), Segment::Key(item)) => {
                enter(&pairs.get(*item)?.0)
            }
            (Entered::Value(Value::Pairs(pairs)), Segment::Value(item)) => {
                enter(&pairs.get(*item)?.1)
            }
            (Entered::Expression(expression), Segment::Root) => match expression.root() {
                Root::Call(call) => Entered::Call(call),
                Root::Input(_) | Root::Hole => return None,
            },
            (Entered::Expression(expression), Segment::Method(method)) => {
                Entered::Call(expression.methods().get(*method)?)
            }
            _ => return None,
        };
    }
    match node {
        Entered::Expression(expression) => Some(expression),
        _ => None,
    }
}

/// Whether the root of `expression` is a numeric literal without an explicit dtype: an integer or
/// a float literal.
pub fn root_is_a_numeric_literal_without_dtype(expression: &Expression) -> bool {
    matches!(expression.root(), Root::Call(call)
        if call.entry_id() == "polars.lit"
            && call.argument("dtype").is_none()
            && matches!(call.argument("value"), Some(Value::Integer(_) | Value::Float(_))))
}

/// The class the tables are held to after the root of `expression`, given `followed`, the class of
/// the location the root follows, which is where the tables are asked of it.
///
/// Where the root is a numeric literal without an explicit dtype and the call is given an
/// operand, the walk adapts the literal to the operand there, as Polars does when it coerces the
/// two, so `followed` is the dtype the literal takes beside the operand, which no schema of the
/// literal alone gives: Polars gives the literal alone the dtype it falls back to. The root
/// of such an expression is held to what the walk says the call gives itself, where that differs
/// from `followed`; any other root is held to `followed`, for what a
/// function says it gives is not what its arguments make of it.
pub fn class_at_root(
    step: &Step,
    expression: &WalkedExpression,
    followed: Option<Representative>,
) -> Option<Representative> {
    let without_dtype = expression_at(step, expression.location())
        .is_some_and(root_is_a_numeric_literal_without_dtype);
    let given = expression
        .calls()
        .first()
        .and_then(|root| root.verdict())
        .and_then(|verdict| verdict.allowance())
        .and_then(|allowance| allowance.result())
        .and_then(|result| result.class())
        .filter(|_| without_dtype);
    match (given, followed) {
        (Some(given), Some(followed)) if given != followed => Some(given),
        (_, followed) => followed,
    }
}

/// The class of what `location` follows, when it follows a value of one. Where the values are
/// evaluated on the rows of each group, which an aggregate and a predicate of a group by are, what
/// is many values is a list of them for each group: a list of the scalar dtype the tables measured,
/// and no class for a list of a dtype that is no scalar.
#[must_use]
pub fn claimed_class(
    insertion_point: Option<allowed::InsertionPoint>,
    by_group: bool,
) -> Option<Representative> {
    match insertion_point?.after() {
        allowed::After::Value {
            dtype,
            result_length: shape,
        } if by_group && shape != dageist_catalog::allowed::ResultLength::Scalar => {
            dageist_catalog::allowed::Inner::of_class(dtype).map(Representative::List)
        }
        allowed::After::Value { dtype, .. } => Some(dtype),
        _ => None,
    }
}

/// The class the walk says `expression`, the expression of `step` at its location, has after its
/// root and after each of its methods, as Polars is held
/// to it: in an aggregate and a predicate of a group by, what is many values is a list of them for
/// each group, and its root is held to what [`class_at_root`] says there as elsewhere, for a
/// numeric literal without an explicit dtype is a scalar, of which no group makes a list.
#[must_use]
pub fn claimed_classes(
    step: &Step,
    expression: &WalkedExpression,
) -> (Option<Representative>, Vec<Option<Representative>>) {
    let insertion_points = expression.insertion_points();
    // A part of a body is not gathered for each group, whatever holds the body.
    let by_group = !expression.is_in_a_body()
        && expression.context().is_some_and(|context| {
            matches!(
                context.outer(),
                dageist_catalog::allowed::Outer::Aggregate
                    | dageist_catalog::allowed::Outer::Having
            )
        });
    let followed = insertion_points
        .first()
        .copied()
        .and_then(|insertion_point| claimed_class(insertion_point, by_group));
    let root = class_at_root(step, expression, followed);
    let methods = insertion_points
        .iter()
        .skip(1)
        .copied()
        .map(|insertion_point| claimed_class(insertion_point, by_group))
        .collect();
    (root, methods)
}

/// Why Polars is not asked of `step` on `source`, where it is not: a group or a window evaluates
/// a constant body of `list.agg`, `arr.agg` or `arr.eval`, or it holds a window grouping, a sample
/// with replacement, a range for each row or in a body, a `repeat_by`, a `reshape` or a `hist` of
/// more than the grids and the campaigns count.
fn not_asked(step: &Step, source: &DataFrame, tables: Tables) -> Option<&'static str> {
    if crate::constant_body::is_in_a_group_of_step(step) {
        Some(crate::doc::CONSTANT_BODY_NOT_ASKED)
    } else if crate::window_size::past_what_is_asked_of_step(step, source, tables) {
        Some(crate::doc::WINDOW_NOT_ASKED)
    } else if crate::sample::past_what_is_asked_of_step(step, source, tables) {
        Some(crate::doc::SAMPLE_NOT_ASKED)
    } else if crate::range_size::past_what_is_asked_of_step(step, source, tables) {
        Some(crate::doc::RANGE_NOT_ASKED)
    } else if crate::repeat_size::past_what_is_asked_of_step(step, source, tables) {
        Some(crate::doc::REPEAT_NOT_ASKED)
    } else if crate::shape_size::past_what_is_asked_of_step(step, source, tables) {
        Some(crate::doc::SHAPE_NOT_ASKED)
    } else {
        None
    }
}

/// The refusal of a step that Polars is not asked of, for `reason`.
fn held_back(step: &Step, index: usize, reason: &str) -> Refused {
    Refused {
        location: Location::of_step(index, Some(step.id().clone())),
        reason: reason.to_owned(),
        at_build: true,
    }
}

/// Resolves the schema of `step`, the `index`th of a document, on `source`, and the dtypes of its
/// expressions; `None` for a step that cannot be asked.
pub fn resolve_schema(
    step: &Step,
    index: usize,
    source: &DataFrame,
    tables: Tables,
) -> Option<Resolved> {
    if let Some(reason) = not_asked(step, source, tables) {
        return Some(Resolved {
            schema: Err(held_back(step, index, reason)),
            traces: Vec::new(),
        });
    }
    let mut asking = Asking::new(step, index, source, tables, true);
    let built = match asking.step(step, source.clone().lazy()) {
        Ok(frame) => frame,
        Err(Stop::CannotAsk) => return None,
        Err(Stop::Refused(refused)) => {
            return Some(Resolved {
                schema: Err(refused),
                traces: asking.traces,
            });
        }
    };
    let schema = built
        .clone()
        .collect_schema()
        .map_err(|error| asking.polars_refusal(&error));
    Some(Resolved {
        schema,
        traces: asking.traces,
    })
}

/// Whether Polars accepts `step`, the `index`th of a document, on the schema of `source` at schema
/// resolution: no expression is traced and no row is read, so a grid of many cells asks it cheaply.
/// `None` for a step that cannot be asked.
pub fn schema_of(
    step: &Step,
    index: usize,
    source: &DataFrame,
    tables: Tables,
) -> Option<Result<SchemaRef, Refused>> {
    if let Some(reason) = not_asked(step, source, tables) {
        return Some(Err(held_back(step, index, reason)));
    }
    let mut asking = Asking::new(step, index, source, tables, false);
    let built = match asking.step(step, source.clone().lazy()) {
        Ok(frame) => frame,
        Err(Stop::CannotAsk) => return None,
        Err(Stop::Refused(refused)) => return Some(Err(refused)),
    };
    Some(
        built
            .clone()
            .collect_schema()
            .map_err(|error| asking.polars_refusal(&error)),
    )
}

/// The plan of `step`, the first of a document, on `working`, as [`collect_on`] builds it, or the
/// first line of why it cannot be built. Nothing is executed, so no size is guarded.
pub fn plan_of_step(step: &Step, working: &DataFrame, tables: Tables) -> Result<LazyFrame, String> {
    let mut asking = Asking::new(step, 0, working, tables, true);
    match asking.step(step, working.clone().lazy()) {
        Ok(frame) => Ok(frame),
        Err(Stop::Refused(refused)) => Err(refused.reason),
        Err(Stop::CannotAsk) => Err("the step cannot be asked".to_owned()),
    }
}

/// The first `limit` rows of the table `step` gives on `working`, or the first line of why not.
pub fn collect(
    step: &Step,
    index: usize,
    working: &DataFrame,
    tables: Tables,
    limit: usize,
) -> Result<DataFrame, String> {
    collect_on(Engine::Auto, step, index, working, tables, limit)
}

/// The first `limit` rows of the table `step` gives on `working`, run by `engine`, or the first
/// line of why not.
pub fn collect_on(
    engine: Engine,
    step: &Step,
    index: usize,
    working: &DataFrame,
    tables: Tables,
    limit: usize,
) -> Result<DataFrame, String> {
    if let Some(reason) = not_asked(step, working, tables) {
        return Err(reason.to_owned());
    }
    collect_unguarded(engine, step, index, working, tables, limit)
}

/// [`collect_on`] without the guards of a size. The caller bounds what `step` makes by itself, as a
/// test of a guard does.
pub(crate) fn collect_unguarded(
    engine: Engine,
    step: &Step,
    index: usize,
    working: &DataFrame,
    tables: Tables,
    limit: usize,
) -> Result<DataFrame, String> {
    let mut asking = Asking::new(step, index, working, tables, true);
    let frame = match asking.step(step, working.clone().lazy()) {
        Ok(frame) => frame,
        Err(Stop::Refused(refused)) => return Err(refused.reason),
        Err(Stop::CannotAsk) => return Err("the step cannot be asked".to_owned()),
    };
    frame
        .limit(IdxSize::try_from(limit).unwrap_or(IdxSize::MAX))
        .collect_with_engine(engine)
        .map(|result| match result {
            QueryResult::Single(frame) => frame,
            QueryResult::Multiple(_) => DataFrame::empty(),
        })
        .map_err(|error| first_line(&error.to_string()))
}

/// The plan of the steps `steps` of a document on `source`: each step is built on the plan of the
/// one before it, and no table is collected between them, as the output of a document is executed.
///
/// # Errors
///
/// The first line of why a step cannot be built.
pub fn plan_of(steps: &[Step], source: LazyFrame, tables: Tables) -> Result<LazyFrame, String> {
    let mut frame = source;
    for (index, step) in steps.iter().enumerate() {
        let schema = frame
            .collect_schema()
            .map_err(|error| first_line(&error.to_string()))?;
        let source = DataFrame::empty_with_schema(&schema);
        if crate::constant_body::is_in_a_group_of_step(step) {
            return Err(crate::doc::CONSTANT_BODY_NOT_ASKED.to_owned());
        }
        // A window grouping reads the rows that the steps before it leave: they are executed, so
        // that its windows are counted on them.
        if crate::window_size::groups_by_windows(step) {
            let rows = catch_unwind(AssertUnwindSafe(|| frame.clone().collect()));
            let held = match rows {
                Ok(Ok(rows)) => crate::window_size::past_what_is_asked_of_step(step, &rows, tables),
                _ => true,
            };
            if held {
                return Err(crate::doc::WINDOW_NOT_ASKED.to_owned());
            }
        }
        if crate::sample::past_what_is_asked_of_step(step, &source, tables) {
            return Err(crate::doc::SAMPLE_NOT_ASKED.to_owned());
        }
        // The rows that the steps before this one leave are not known, so no size of a range for
        // each row, or of a range or a repeat in a body, can be worked out in a plan of several
        // steps.
        if crate::range_size::names_a_range(step) {
            return Err(crate::doc::RANGE_NOT_ASKED.to_owned());
        }
        // Nor is any size of the lists of `repeat_by`.
        if crate::repeat_size::names_a_repeat(step) {
            return Err(crate::doc::REPEAT_NOT_ASKED.to_owned());
        }
        // Nor how often a `reshape` or a `hist` makes its values.
        if crate::shape_size::makes_a_shape(step) {
            return Err(crate::doc::SHAPE_NOT_ASKED.to_owned());
        }
        let mut asking = Asking::new(step, index, &source, tables, true);
        frame = match asking.step(step, frame) {
            Ok(frame) => frame,
            Err(Stop::Refused(refused)) => return Err(refused.reason),
            Err(Stop::CannotAsk) => return Err("the step cannot be asked".to_owned()),
        };
    }
    Ok(frame)
}

/// The first `limit` rows of the table [`plan_of`] the steps `steps` on `working` gives, run by
/// `engine`, or the first line of why not.
pub fn collect_plan_on(
    engine: Engine,
    steps: &[Step],
    working: &DataFrame,
    tables: Tables,
    limit: usize,
) -> Result<DataFrame, String> {
    plan_of(steps, working.clone().lazy(), tables)?
        .limit(IdxSize::try_from(limit).unwrap_or(IdxSize::MAX))
        .collect_with_engine(engine)
        .map(|result| match result {
            QueryResult::Single(frame) => frame,
            QueryResult::Multiple(_) => DataFrame::empty(),
        })
        .map_err(|error| first_line(&error.to_string()))
}

/// What Polars said when it refused `step`, the `index`th of a document, on `working`: at schema
/// resolution, or at the execution of the first rows of the table; `None` where it did neither. A
/// step that cannot be asked is not one that Polars refused.
pub fn refusal_of(
    step: &Step,
    index: usize,
    working: &DataFrame,
    tables: Tables,
) -> Option<String> {
    let resolved = resolve_schema(step, index, working, tables)?;
    if let Err(refused) = resolved.schema {
        return Some(refused.reason);
    }
    collect(step, index, working, tables, 100).err()
}

/// Why the step was not built.
enum Stop {
    Refused(Refused),
    /// It holds what cannot be asked: a hole.
    CannotAsk,
}

/// An expression partway built: an expression, or a condition that waits for its next method.
enum Built {
    Expr(Expr),
    Condition(Conditional),
}

/// The call that groups a step: how it is built and with what.
struct Grouping {
    build: fn(LazyFrame, &Arguments) -> Result<LazyGroupBy, BuildError>,
    arguments: Arguments,
}

impl Grouping {
    /// The grouping of `frame` by the call that groups, with the keys and the windows it has.
    fn of(&self, frame: LazyFrame) -> Option<LazyGroupBy> {
        (self.build)(frame, &self.arguments).ok()
    }
}

struct Asking<'a> {
    tables: Tables<'a>,
    /// An empty table of the schema the step starts from, when the dtypes of expressions are
    /// wanted.
    probe: Option<LazyFrame>,
    base: Location,
    path: Vec<Segment>,
    /// The named positions, of a step and of the expressions inside it, that hold the expression
    /// being built, outermost first.
    positions: Vec<ContextPosition>,
    /// The scope of `element()` while a body is built, and `None` outside one, or where the dtypes
    /// are not wanted.
    element: Option<ElementScope>,
    /// Whether the expression being built is a part of a body over the elements, whether or not
    /// the dtypes are wanted.
    in_a_body_of_elements: bool,
    /// Where the innermost body is one over the fields of a struct, the dtype of that struct,
    /// `None` where it is not known.
    struct_body: Option<Option<DataType>>,
    traces: Vec<Traced>,
    /// The grouping the step makes, once its call is built: an aggregate and a predicate after it
    /// are evaluated on the rows of each group.
    grouping: Option<Grouping>,
    /// The dtypes of the expressions the call built last was given, by the names of its
    /// parameters.
    given: Vec<(String, DataType)>,
}

impl<'a> Asking<'a> {
    fn new(
        step: &Step,
        index: usize,
        source: &DataFrame,
        tables: Tables<'a>,
        traced: bool,
    ) -> Self {
        Self {
            tables,
            probe: traced.then(|| DataFrame::empty_with_schema(source.schema()).lazy()),
            base: Location::of_step(index, Some(step.id().clone())),
            path: Vec::new(),
            positions: Vec::new(),
            element: None,
            in_a_body_of_elements: false,
            struct_body: None,
            traces: Vec::new(),
            grouping: None,
            given: Vec::new(),
        }
    }

    fn here(&self) -> Location {
        self.path
            .iter()
            .cloned()
            .fold(self.base.clone(), Location::then)
    }

    fn refused<T>(&self, reason: impl ToString) -> Result<T, Stop> {
        Err(Stop::Refused(Refused {
            location: self.here(),
            reason: first_line(&reason.to_string()),
            at_build: false,
        }))
    }

    /// The catalogue's result, with its error placed at the parameter it names.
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
            Stop::Refused(Refused {
                location: path.into_iter().fold(self.base.clone(), Location::then),
                reason: first_line(&error.to_string()),
                at_build: true,
            })
        })
    }

    /// The refusal for a step Polars refused at schema resolution: at the first method of an
    /// expression Polars refused on its own if there is one, and at the step otherwise.
    fn polars_refusal(&self, error: &PolarsError) -> Refused {
        for trace in &self.traces {
            let refused = std::iter::once((Segment::Root, &trace.root))
                .chain(
                    trace
                        .methods
                        .iter()
                        .enumerate()
                        .map(|(at, method)| (Segment::Method(at), method)),
                )
                .find_map(|(segment, said)| match said {
                    Said::Refused(reason) => Some((segment, reason.clone())),
                    _ => None,
                });
            if let Some((segment, reason)) = refused {
                return Refused {
                    location: trace.location.clone().then(segment),
                    reason,
                    at_build: false,
                };
            }
        }
        Refused {
            location: self.base.clone(),
            reason: first_line(&error.to_string()),
            at_build: false,
        }
    }

    /// Whether the root function of an expression may stand in the named positions that hold
    /// the expression: `element` stands only in a pivot's aggregate, and Polars panics where it
    /// stands anywhere else. No other rule keeps a call from Polars.
    fn allowed_in_context(&self, call: &Call) -> Result<(), Stop> {
        let Some(context) = Context::from_context_positions(&self.positions) else {
            return Ok(());
        };
        // A body over the elements is a scope of its own, in which `element` stands.
        if self.in_a_body_of_elements {
            return Ok(());
        }
        match dageist_catalog::allowed::forbids(entry_of(call).id().as_str(), context) {
            Some(rule @ Rule::ElementOnlyInABody) => {
                self.refused(dageist_catalog::allowed::rule_refusal(rule))
            }
            _ => Ok(()),
        }
    }

    fn step(&mut self, step: &Step, input: LazyFrame) -> Result<LazyFrame, Stop> {
        let call = step.call();
        let arguments = self.arguments(call, &[])?;
        let entry = entry_of(call);
        match (entry.kind(), builder(&entry.id())) {
            (EntryKind::Frame, Some(Build::Frame(build))) => self.built(build(input, &arguments)),
            // The calls of a group by follow it, the last of which gives the table.
            (EntryKind::Grouping, Some(Build::Grouping(build))) => {
                self.grouping = Some(Grouping {
                    build,
                    arguments: arguments.clone(),
                });
                let mut group = self.built(build(input, &arguments))?;
                for (at, method) in step.methods().iter().enumerate() {
                    self.path.push(Segment::Method(at));
                    let arguments = self.arguments(method, &[])?;
                    let entry = entry_of(method);
                    match (entry.kind(), builder(&entry.id())) {
                        (EntryKind::GroupedStep, Some(Build::GroupedMethod(build))) => {
                            group = self.built(build(group, &arguments))?
                        }
                        (EntryKind::GroupedEnd, Some(Build::GroupedEnd(build))) => {
                            return self.built(build(group, &arguments));
                        }
                        _ => {
                            return self
                                .refused("a call of a group by follows the call that groups");
                        }
                    }
                    self.path.pop();
                }
                self.refused("a step that groups is finished by its last call")
            }
            _ => self.refused("a step is built from a frame"),
        }
    }

    /// Where the dtypes are wanted and the columns of both tables of `call`, a `join_where`, are
    /// known, makes the probe an empty table of them, and gives the probe it replaces.
    fn probe_of_both(&mut self, call: &Call) -> Option<LazyFrame> {
        let mut first = self.probe.clone()?;
        let Some(Value::Table(name)) = call.argument("other") else {
            return None;
        };
        let mut second = (self.tables.tables)(name)?;
        let both = columns_of_a_join_where(
            first.collect_schema().ok()?.as_ref(),
            second.collect_schema().ok()?.as_ref(),
            join_where_suffix(call),
        )?;
        self.probe
            .replace(DataFrame::empty_with_schema(&both).lazy())
    }

    /// The scope of a body over `body` that the call `call` is given: of the values of the groups
    /// it makes, or of the elements of the lists or arrays it follows, whose dtypes are
    /// `receivers`.
    fn scope_of_a_body(
        &self,
        body: Body,
        call: &Call,
        receivers: &[DataType],
    ) -> Option<ElementScope> {
        let table = self.probe.as_ref()?.clone().collect_schema().ok()?;
        match body {
            Body::GroupValues => ElementScope::of_the_groups(entry_of(call), call, &table),
            Body::ListElements | Body::ArrayElements | Body::PrefixElements => {
                Some(ElementScope::of_the_elements(body, receivers, table))
            }
            Body::StructFields => None,
        }
    }

    /// The arguments of `call`, a method after a value of the dtypes `receivers`, or a call that
    /// follows no value, built.
    fn arguments(&mut self, call: &Call, receivers: &[DataType]) -> Result<Arguments, Stop> {
        let entry = call.entry_id();
        let mut given: Vec<(&str, Argument)> = Vec::new();
        let mut dtypes_given: Vec<(String, DataType)> = Vec::new();
        for argument in call.arguments() {
            self.path
                .push(Segment::Parameter(argument.parameter().to_owned()));
            let position = ContextPosition::of_parameter(entry, argument.parameter());
            self.positions.extend(position);
            let body = entry_of(call)
                .parameter(argument.parameter())
                .and_then(Parameter::body);
            // A predicate of `join_where` sees the columns of both tables.
            let before_both = if entry == JOIN_WHERE && argument.parameter() == "predicates" {
                self.probe_of_both(call)
            } else {
                None
            };
            // An expression in a position that is evaluated against another table's columns, as a
            // join's `right_on` is, sees that table's.
            let table = match position {
                Some(ContextPosition::Outer(outer)) => outer
                    .evaluated_against()
                    .and_then(|table| call.argument(table))
                    .and_then(|table| match table {
                        Value::Table(name) => (self.tables.tables)(name),
                        _ => None,
                    }),
                _ => None,
            };
            let own = table.map(|table| {
                let own = self.probe.take();
                self.probe = own.as_ref().and_then(|_| probe_of(table));
                own
            });
            // A body is built in its own scope, and then the scope around it is that of the calls
            // that follow.
            let outside = body.map(|body| {
                let in_a_struct = self.struct_body.take();
                if body == Body::StructFields {
                    self.struct_body = Some(match receivers {
                        [dtype @ DataType::Struct(_)] => Some(dtype.clone()),
                        _ => None,
                    });
                    return (None, in_a_struct);
                }
                let scope = self.scope_of_a_body(body, call, receivers);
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
            // As the run does, a connected list alone that `is_in` looks a value up in is
            // gathered into one list: a `Series` of the values is the deprecated form.
            let built = match built {
                Argument::Expression(expression)
                    if list_lookup(&entry_of(call).id()) == Some(argument.parameter())
                        && is_a_list_alone(argument.value(), &expression) =>
                {
                    Argument::Expression(expression.implode(true))
                }
                other => other,
            };
            // A body is no value that the call is given.
            if let Argument::Expression(expression) = &built
                && body.is_none()
                && let Some(Said::Dtype(dtype, ..)) =
                    self.resolve(&Built::Expr(expression.clone()), false)
            {
                dtypes_given.push((argument.parameter().to_owned(), dtype));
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
        self.given = dtypes_given;
        // A separator literal is a pattern where the call takes it so, and is asked of Polars as
        // one: Polars would refuse it only at execution.
        for (parameter, text) in patterns_of(call) {
            let typed_expression = entry_of(call).parameters().iter().any(|known| {
                known.name() == parameter && matches!(known.kind(), Kind::Expression(_))
            });
            if typed_expression && let Err(error) = check_pattern(text) {
                return self.built(Err(BuildError::NotAPattern {
                    parameter: parameter.into(),
                    error,
                }));
            }
        }
        self.built(
            Arguments::for_entry(entry_of(call), given)
                .map(|arguments| arguments.reading_scalars_without_dtype_of(call)),
        )
    }

    fn argument(&mut self, value: &Value) -> Result<Argument, Stop> {
        Ok(match value {
            Value::Expression(expression) => Argument::Expression(self.expression(expression)?),
            Value::Columns(names) => Argument::Columns(names.clone()),
            Value::Field(name) => Argument::Field(name.clone()),
            Value::Integer(number) => Argument::Integer(*number),
            Value::Float(number) => Argument::Float(*number),
            Value::String(string) => Argument::String(string.clone()),
            Value::Boolean(boolean) => Argument::Boolean(*boolean),
            Value::Choice(word) => Argument::Choice(word.clone()),
            Value::Dtype(dtype) => Argument::Dtype(
                self.built(
                    try_to_polars_dtype(dtype.as_dtype())
                        .map_err(|error| BuildError::Rejected(EngineError::backend(error))),
                )?,
            ),
            Value::Duration(text) => Argument::Duration(text.clone()),
            Value::Pattern(text) => Argument::Pattern(text.clone()),
            Value::TimeZone(zone) => Argument::TimeZone(zone.clone()),
            Value::Path(text) => Argument::Path(text.clone()),
            Value::None => Argument::PythonNone,
            Value::Table(name) => match (self.tables.tables)(name) {
                Some(table) => Argument::Table(table),
                None => return self.refused(format!("there is no connected table {name:?}")),
            },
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

    /// Builds `expression` method by method and, when the dtypes are wanted, resolves the dtype of
    /// each prefix of it.
    fn expression(&mut self, expression: &Expression) -> Result<Expr, Stop> {
        let location = self.here();
        let from_element = matches!(
            expression.root(),
            Root::Call(call) if call.entry_id() == "polars.element"
        );
        self.path.push(Segment::Root);
        let mut state = match expression.root() {
            Root::Call(call) => {
                self.allowed_in_context(call)?;
                let arguments = self.arguments(call, &[])?;
                let entry = entry_of(call);
                match (entry.kind(), builder(&entry.id())) {
                    (EntryKind::Function, Some(Build::Function(build))) => {
                        Built::Expr(self.built(build(&arguments))?)
                    }
                    (EntryKind::Condition, Some(Build::Condition(build))) => {
                        Built::Condition(self.built(build(&arguments))?)
                    }
                    _ => return self.refused("a call that cannot stand here"),
                }
            }
            Root::Input(name) => match (self.tables.literals)(name) {
                Some(literal) => Built::Expr(literal),
                None => {
                    return self.refused(format!("there is no connected value or list {name:?}"));
                }
            },
            Root::Hole => return Err(Stop::CannotAsk),
        };
        self.path.pop();
        let root = self.traced(&state, from_element);
        let root_output_names = self.names_of(&state, from_element);
        let mut methods = Vec::with_capacity(expression.methods().len());
        let mut method_output_names = Vec::with_capacity(expression.methods().len());
        for (at, method) in expression.methods().iter().enumerate() {
            self.path.push(Segment::Method(at));
            // A duration literal is a duration string where the call takes it so, and is asked of
            // Polars for the `Datetime` or `Date` it is applied to. The `period` and the `offset`
            // of `Expr.rolling` are read against its index column, and Polars is asked of them as
            // the call runs, as it is of those of a step that groups by windows.
            let durations = durations_of(method);
            let follows_the_value =
                |using: DurationUse| !using.follows_a_key() && !using.follows_an_index();
            if durations
                .iter()
                .any(|(.., using)| follows_the_value(*using))
            {
                let value = match self.scoped(&state).as_deref() {
                    Some([dtype]) => Some(Said::of_dtype(dtype)),
                    _ => self.resolve(&state, from_element),
                };
                let temporal = match value {
                    Some(Said::Dtype(dtype @ (DataType::Datetime(..) | DataType::Date), ..)) => {
                        dtype
                    }
                    _ => any_datetime(),
                };
                for &(parameter, text, using) in &durations {
                    if !follows_the_value(using) {
                        continue;
                    }
                    if let Err(error) = check_duration(text, using, &temporal) {
                        return self.built(Err(BuildError::NotADuration {
                            parameter: parameter.into(),
                            error,
                        }));
                    }
                }
            }
            let entry = entry_of(method);
            let followed = if entry.body_parameter().is_some() || entry.takes_struct_items() {
                self.receivers(&state, from_element)
            } else {
                Vec::new()
            };
            let arguments = self.arguments(method, &followed)?;
            // The length of a window follows the key it is given, which constrains it only where
            // the key is an integer, a `Date` or a `Datetime`.
            for &(parameter, text, using) in &durations {
                if !using.follows_a_key() {
                    continue;
                }
                let key = self
                    .given
                    .iter()
                    .find(|(name, _)| name == "by")
                    .map(|(_, dtype)| dtype);
                let temporal = match (
                    key,
                    TemporalDtype::of_a_window_key(key.map(from_polars_dtype).as_ref()),
                ) {
                    (_, None) => continue,
                    (_, Some(TemporalDtype::Counted)) => counted_key(),
                    // A `Date` or `Datetime` key is asked as it is given.
                    (Some(dtype), Some(_)) => dtype.clone(),
                    (None, Some(_)) => {
                        // The key's dtype is not known: the string is refused only where no key
                        // dtype reads it.
                        if check_duration(text, using, &counted_key()).is_ok() {
                            continue;
                        }
                        any_datetime()
                    }
                };
                if let Err(error) = check_duration(text, using, &temporal) {
                    return self.built(Err(BuildError::NotADuration {
                        parameter: parameter.into(),
                        error,
                    }));
                }
            }
            let entry = entry_of(method);
            state = match (entry.kind(), builder(&entry.id()), state) {
                (EntryKind::Expression, Some(Build::Expression(build)), Built::Expr(receiver)) => {
                    Built::Expr(self.built(build(receiver, &arguments))?)
                }
                (
                    EntryKind::Expression,
                    Some(Build::Expression(build)),
                    Built::Condition(condition),
                ) => {
                    let receiver = self.built(condition.into_expr())?;
                    Built::Expr(self.built(build(receiver, &arguments))?)
                }
                (
                    EntryKind::ConditionStep,
                    Some(Build::ConditionMethod(build)),
                    Built::Condition(condition),
                ) => Built::Condition(self.built(build(condition, &arguments))?),
                (
                    EntryKind::ConditionEnd,
                    Some(Build::ConditionEnd(build)),
                    Built::Condition(condition),
                ) => Built::Expr(self.built(build(condition, &arguments))?),
                _ => return self.refused("a call that cannot stand here"),
            };
            self.path.pop();
            methods.push(self.traced(&state, from_element));
            method_output_names.push(self.names_of(&state, from_element));
        }
        if let (Some(root), true) = (root, self.probe.is_some()) {
            self.traces.push(Traced {
                location,
                root,
                methods: methods.into_iter().flatten().collect(),
                root_output_names,
                method_output_names,
                from_element,
            });
        }
        match state {
            Built::Expr(expr) => Ok(expr),
            Built::Condition(condition) => self.built(condition.into_expr()),
        }
    }

    /// What `state` has where a report says it: what it gives where it stands, which in an
    /// aggregate or a predicate of a group by is what it gives for each group, a value for an
    /// expression that aggregates and a list of the values of the group for one that does not.
    fn traced(&self, state: &Built, from_element: bool) -> Option<Said> {
        if from_element && !self.in_a_body_of_elements {
            return self.in_the_scope(state);
        }
        let in_a_group = matches!(
            Context::from_context_positions(&self.positions).map(|context| context.outer()),
            Some(
                dageist_catalog::allowed::Outer::Aggregate
                    | dageist_catalog::allowed::Outer::Having
            )
        );
        // A part of a body over the elements is not evaluated on the groups.
        let in_a_group = in_a_group && !self.in_a_body_of_elements && self.struct_body.is_none();
        let (Some(grouping), Some(probe), true) = (&self.grouping, &self.probe, in_a_group) else {
            return self.resolve(state, false);
        };
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => match condition.clone().into_expr() {
                Ok(expr) => expr,
                Err(_) => return Some(Said::Unsaid),
            },
        };
        let mut keyed = grouping.of(probe.clone())?.agg(Vec::<Expr>::new());
        let kept = match keyed.collect_schema() {
            Ok(schema) => schema.len(),
            Err(error) => return Some(Said::Refused(first_line(&error.to_string()))),
        };
        // Named apart from the keys, as a key that it reads would be named as the key is.
        let mut frame = grouping
            .of(probe.clone())?
            .agg([expr.name().prefix("traced ")]);
        Some(match frame.collect_schema() {
            Ok(schema) => {
                let dtypes: Vec<&DataType> =
                    schema.iter().skip(kept).map(|(_, dtype)| dtype).collect();
                match dtypes.as_slice() {
                    [dtype] => Said::of_dtype(dtype),
                    _ => Said::Unsaid,
                }
            }
            Err(error) => Said::Refused(first_line(&error.to_string())),
        })
    }

    /// The dtypes of the value `state` is, which a call with a body that follows it is given.
    fn receivers(&self, state: &Built, from_element: bool) -> Vec<DataType> {
        if self.probe.is_none() {
            return Vec::new();
        }
        let scoped = from_element || self.in_a_body_of_elements;
        let (Built::Expr(expr), Some(mut probe)) = (state, self.probe.clone()) else {
            return Vec::new();
        };
        if self.struct_body.is_some() {
            return self.in_a_struct_body(expr).unwrap_or_default();
        }
        match (&self.element, scoped) {
            (Some(scope), true) => scope.dtypes_of(expr).into_iter().flatten().collect(),
            _ => {
                if let Some(dtypes) = self.element.as_ref().and_then(|scope| scope.resolved(expr)) {
                    return dtypes;
                }
                probe = probe.select([expr.clone()]);
                probe.collect_schema().map_or_else(
                    |_| Vec::new(),
                    |schema| schema.iter().map(|(_, dtype)| dtype.clone()).collect(),
                )
            }
        }
    }

    /// What `state`, a part of a body from `element()`, has over the values of its scope, where
    /// the dtypes are wanted: the dtype Polars gives it, where the values are those of one column.
    /// What Polars refuses is not said, for the step engine does not locate a refusal by it.
    fn in_the_scope(&self, state: &Built) -> Option<Said> {
        self.probe.as_ref()?;
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => match condition.clone().into_expr() {
                Ok(expr) => expr,
                Err(_) => return Some(Said::Unsaid),
            },
        };
        if self.struct_body.is_some() {
            return Some(match self.in_a_struct_body(&expr).as_deref() {
                Some([dtype]) => Said::of_dtype(dtype),
                _ => Said::Unsaid,
            });
        }
        let dtypes = self.element.as_ref().map(|scope| scope.dtypes_of(&expr));
        Some(match dtypes.as_deref() {
            Some([Some(dtype)]) => Said::of_dtype(dtype),
            _ => Said::Unsaid,
        })
    }

    /// The names of the columns `state` gives when Polars resolves its schema, where the dtypes are
    /// wanted and Polars does: `None` for `element()`, and where Polars refuses it. An expression
    /// asked in the groups of a group by is given the prefix `traced ` apart from the keys, as its
    /// dtype is, so that no key it reads names it as the key is named, and the prefix is taken off
    /// the names it gives.
    fn names_of(&self, state: &Built, from_element: bool) -> Option<Vec<String>> {
        let probe = self.probe.as_ref()?;
        let in_a_group = matches!(
            Context::from_context_positions(&self.positions).map(|context| context.outer()),
            Some(
                dageist_catalog::allowed::Outer::Aggregate
                    | dageist_catalog::allowed::Outer::Having
            )
        );
        if from_element {
            return None;
        }
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => condition.clone().into_expr().ok()?,
        };
        if let (true, Some(grouping)) = (in_a_group, &self.grouping) {
            let mut keyed = grouping.of(probe.clone())?.agg(Vec::<Expr>::new());
            let kept = keyed.collect_schema().ok()?.len();
            let mut frame = grouping
                .of(probe.clone())?
                .agg([expr.name().prefix("traced ")]);
            let schema = frame.collect_schema().ok()?;
            return schema
                .iter_names()
                .skip(kept)
                .map(|name| name.as_str().strip_prefix("traced ").map(ToOwned::to_owned))
                .collect();
        }
        let mut frame = probe.clone().select([expr]);
        let schema = frame.collect_schema().ok()?;
        Some(schema.iter_names().map(ToString::to_string).collect())
    }

    /// The dtypes `state`, a part of a body, has over the values of the body's scope, where it
    /// stands in one and Polars resolves it there.
    fn scoped(&self, state: &Built) -> Option<Vec<DataType>> {
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => condition.clone().into_expr().ok()?,
        };
        if self.struct_body.is_some() {
            return self.in_a_struct_body(&expr);
        }
        self.element.as_ref()?.resolved(&expr)
    }

    /// The dtypes `part`, a part of a struct body, has, where the dtype of the struct is known
    /// and Polars resolves it.
    fn in_a_struct_body(&self, part: &Expr) -> Option<Vec<DataType>> {
        let fields = self.struct_body.as_ref()?.as_ref()?;
        ElementScope::over_a_struct(self.element.as_ref(), self.probe.as_ref()?, fields, part)
    }

    /// What `state` has, when the dtypes are wanted: the dtype Polars gives it, or its refusal.
    fn resolve(&self, state: &Built, from_element: bool) -> Option<Said> {
        let probe = self.probe.as_ref()?;
        if from_element && !self.in_a_body_of_elements {
            return Some(Said::Unsaid);
        }
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => match condition.clone().into_expr() {
                Ok(expr) => expr,
                Err(_) => return Some(Said::Unsaid),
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
        if let Some(dtypes) = in_a_body {
            return Some(match dtypes.as_slice() {
                [dtype] => Said::of_dtype(dtype),
                _ => Said::Unsaid,
            });
        }
        // What Polars refuses in the body it refuses at the call that holds it.
        if self.in_a_body_of_elements || self.struct_body.is_some() {
            return Some(Said::Unsaid);
        }
        let mut frame = probe.clone().select([expr]);
        Some(match frame.collect_schema() {
            Ok(schema) => {
                let dtypes: Vec<&DataType> = schema.iter().map(|(_, dtype)| dtype).collect();
                match dtypes.as_slice() {
                    [dtype] => Said::of_dtype(dtype),
                    _ => Said::Unsaid,
                }
            }
            Err(error) => Said::Refused(first_line(&error.to_string())),
        })
    }
}

/// An empty table of the schema of `table`, if Polars can work it out.
fn probe_of(table: LazyFrame) -> Option<LazyFrame> {
    let mut table = table;
    let schema: SchemaRef = table.collect_schema().ok()?;
    Some(DataFrame::empty_with_schema(&schema).lazy())
}

/// The string `expression` holds when it is a string literal alone: a literal with no dtype and no
/// methods after it.
fn string_literal(expression: &Expression) -> Option<&String> {
    if !expression.methods().is_empty() {
        return None;
    }
    let Root::Call(call) = expression.root() else {
        return None;
    };
    if call.entry_id() != "polars.lit" || call.arguments().len() != 1 {
        return None;
    }
    match call.argument("value")? {
        Value::String(string) => Some(string),
        _ => None,
    }
}

/// The patterns `call` was given that are regular expressions, each by its parameter's name and as
/// written: a value of `Kind::Pattern`, and the separator of a split, which is an expression, where
/// it is a string literal alone, unless the Boolean parameter that `literal_parameter` names makes
/// it a literal string.
fn patterns_of(call: &Call) -> Vec<(&'static str, &str)> {
    let entry = entry_of(call);
    entry
        .parameters()
        .iter()
        .filter_map(|parameter| {
            let text = match (call.argument(parameter.name())?, parameter.kind()) {
                (Value::Pattern(text), Kind::Pattern) => text,
                (Value::Expression(expression), Kind::Expression(_)) => string_literal(expression)?,
                _ => return None,
            };
            let plain =
                parameter
                    .literal_parameter()
                    .is_some_and(|boolean| match call.argument(boolean) {
                        Some(Value::Boolean(Some(set))) => *set,
                        _ => entry
                            .parameters()
                            .iter()
                            .find(|other| other.name() == boolean)
                            .is_some_and(|other| {
                                other.default().value() == DefaultValue::Boolean(true)
                            }),
                    });
            let may_be_one =
                parameter.kind() == Kind::Pattern || parameter.literal_parameter().is_some();
            (may_be_one && !plain).then_some((parameter.name(), text.as_str()))
        })
        .collect()
}

/// The durations `call` was given that are duration strings, each by its parameter's name and as
/// written: the parameters that hold a duration string where an expression is a string literal
/// alone.
fn durations_of(call: &Call) -> Vec<(&'static str, &str, DurationUse)> {
    entry_of(call)
        .parameters()
        .iter()
        .filter_map(|parameter| {
            let using = parameter.duration_string()?;
            match call.argument(parameter.name())? {
                Value::Expression(expression) => Some((
                    parameter.name(),
                    string_literal(expression)?.as_str(),
                    using,
                )),
                Value::Duration(text) => Some((parameter.name(), text.as_str(), using)),
                _ => None,
            }
        })
        .collect()
}
