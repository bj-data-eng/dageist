//! The step document as a value: steps, the calls they are made of, and the
//! arguments of those calls.
//!
//! Each step has been checked on the way in, whether it was read from
//! JSON or put together in code: an entry stands only where it can, its
//! arguments fit the entry's parameters, and the methods of a `pl.when`
//! expression follow one another in the order Polars needs. What can only be
//! known with tables, such as whether a column exists, is left to the schema
//! resolution of the document.

use dageist_catalog::call::{
    ConditionStage, GroupStage, first_non_finite, validate_named_arguments,
};
use dageist_catalog::{ArgumentError, ArgumentPart, Entry, Kind, ValueType};

use crate::allowed::Literal;

use super::error::{CallPosition, Cause, DocumentRefusal, Location, Segment};
use super::{MAX_NESTING, write};

use dageist_engine_contract::{Call, Expression, NamedArgument, Root, StepId, Value};

/// A use of `entry` with arguments given by parameter name.
///
/// # Errors
///
/// When an argument is unknown, repeated or does not fit its parameter,
/// a float is not finite, or a nested expression is refused. The `Location`
/// can include an item or a pair entry.
pub fn checked_call<'a>(
    entry: &'static Entry,
    arguments: impl IntoIterator<Item = (&'a str, Value)>,
) -> Result<Call, DocumentRefusal> {
    let call = Call::from_parts(
        entry.id().as_str(),
        arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value))
            .collect(),
    );
    check_call(&call, entry)?;
    Ok(call)
}

fn checked_entry(call: &Call) -> Result<&'static Entry, DocumentRefusal> {
    let entry = function(call.entry_id())?;
    check_call(call, entry)?;
    Ok(entry)
}

fn check_call(call: &Call, entry: &Entry) -> Result<(), DocumentRefusal> {
    validate_named_arguments(entry, call.arguments()).map_err(refused_argument)?;
    if let Some(path) = first_non_finite(call.arguments()) {
        return Err(DocumentRefusal::new(Cause::NotFinite).under_all(path));
    }
    for given in call.arguments() {
        check_nested_expressions(given.value())
            .map_err(|error| error.under(Segment::Parameter(given.parameter().to_owned())))?;
    }
    Ok(())
}

fn refused_argument(error: ArgumentError) -> DocumentRefusal {
    let parameter = Segment::Parameter(error.parameter().to_owned());
    let inside = error
        .parts()
        .map(|part| match *part {
            ArgumentPart::Item(at) => Segment::Item(at),
            ArgumentPart::Key(at) => Segment::Key(at),
            ArgumentPart::Value(at) => Segment::Value(at),
        })
        .collect();
    DocumentRefusal::new(Cause::Arguments(error.into()))
        .under_all(inside)
        .under(parameter)
}

fn check_nested_expressions(value: &Value) -> Result<(), DocumentRefusal> {
    match value {
        Value::Expression(expression) => check_expression(expression.root(), expression.methods())?,
        Value::List(items) => {
            for (at, item) in items.iter().enumerate() {
                check_nested_expressions(item).map_err(|error| error.under(Segment::Item(at)))?;
            }
        }
        Value::Pairs(pairs) => {
            for (at, (key, value)) in pairs.iter().enumerate() {
                check_nested_expressions(key).map_err(|error| error.under(Segment::Key(at)))?;
                check_nested_expressions(value).map_err(|error| error.under(Segment::Value(at)))?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn check_position(position: CallPosition, entry: &'static Entry) -> Result<(), Cause> {
    if position.accepts(entry) {
        Ok(())
    } else {
        Err(Cause::WrongPosition {
            entry: entry.id().as_str(),
            applies: entry.applies(),
            position,
        })
    }
}

/// The entry of a call in a step admitted by the editor.
pub(super) fn admitted_entry(call: &Call) -> &'static Entry {
    dageist_catalog::entry(call.entry_id()).expect("an admitted call has a catalogue entry")
}

impl Step {
    /// The way to the first hole in the step, in the order the walk follows,
    /// from the step to the root that is that hole: `None` when the step holds
    /// no hole.
    #[must_use]
    pub fn first_hole(&self) -> Option<Vec<Segment>> {
        let mut path = Vec::new();
        if hole_in_call(self.call(), &mut path) {
            return Some(path);
        }
        for (at, method) in self.methods().iter().enumerate() {
            path.push(Segment::Method(at));
            if hole_in_call(method, &mut path) {
                return Some(path);
            }
            path.pop();
        }
        None
    }
}

fn hole_in_call(call: &Call, path: &mut Vec<Segment>) -> bool {
    for given in call.arguments() {
        path.push(Segment::Parameter(given.parameter().to_owned()));
        if hole_in_value(given.value(), path) {
            return true;
        }
        path.pop();
    }
    false
}

/// Whether `value` holds a hole, a part still to be picked.
pub(super) fn holds_a_hole(value: &Value) -> bool {
    hole_in_value(value, &mut Vec::new())
}

fn hole_in_value(value: &Value, path: &mut Vec<Segment>) -> bool {
    match value {
        Value::Expression(expression) => hole_in_expression(expression, path),
        Value::List(items) => items.iter().enumerate().any(|(at, item)| {
            path.push(Segment::Item(at));
            hole_in_value(item, path) || {
                path.pop();
                false
            }
        }),
        Value::Pairs(pairs) => pairs.iter().enumerate().any(|(at, (key, entry))| {
            path.push(Segment::Key(at));
            if hole_in_value(key, path) {
                return true;
            }
            path.pop();
            path.push(Segment::Value(at));
            hole_in_value(entry, path) || {
                path.pop();
                false
            }
        }),
        _ => false,
    }
}

fn hole_in_expression(expression: &Expression, path: &mut Vec<Segment>) -> bool {
    path.push(Segment::Root);
    match expression.root() {
        Root::Hole => return true,
        Root::Call(root) if hole_in_call(root, path) => return true,
        Root::Call(_) | Root::Input(_) => {}
    }
    path.pop();
    for (at, method) in expression.methods().iter().enumerate() {
        path.push(Segment::Method(at));
        if hole_in_call(method, path) {
            return true;
        }
        path.pop();
    }
    false
}

/// The expression whose root is `root`, with the methods in `methods`.
///
/// # Errors
///
/// When a call or its arguments are refused, a method of a `pl.when` expression does not
/// follow what comes before it, or the expression ends in a condition that
/// still lacks its `then`. The `Location` is `root` or the method.
pub fn checked_expression(root: Root, methods: Vec<Call>) -> Result<Expression, DocumentRefusal> {
    check_expression(&root, &methods)?;
    Ok(Expression::from_parts(root, methods))
}

fn check_expression(root: &Root, methods: &[Call]) -> Result<(), DocumentRefusal> {
    let root_entry = match root {
        Root::Input(_) | Root::Hole => None,
        Root::Call(call) => {
            let entry = checked_entry(call).map_err(|error| error.under(Segment::Root))?;
            check_position(CallPosition::Root, entry)
                .map_err(|cause| DocumentRefusal::new(cause).under(Segment::Root))?;
            Some(entry)
        }
    };
    let mut stage = ConditionStage::from_root(root_entry);
    for (at, method) in methods.iter().enumerate() {
        let refused = |cause| DocumentRefusal::new(cause).under(Segment::Method(at));
        let entry = checked_entry(method).map_err(|error| error.under(Segment::Method(at)))?;
        check_position(CallPosition::Method, entry).map_err(refused)?;
        stage = stage.after(entry).map_err(|need| {
            refused(Cause::OutOfOrder {
                entry: entry.id().as_str(),
                needs: need.name(),
                found: stage.name(),
            })
        })?;
    }
    if stage.needs_then() {
        let last = methods
            .len()
            .checked_sub(1)
            .map_or(Segment::Root, Segment::Method);
        return Err(DocumentRefusal::new(Cause::UnfinishedCondition { needs: "then" }).under(last));
    }
    Ok(())
}

/// One step of the document: a method of a lazy frame or a function of tables, such as
/// `polars.concat`, under a name, and, where the method groups, giving a group by and not a table,
/// the calls on the group by that follow it: at most one `having`, then exactly one call that
/// finishes the grouping in a table. A step is held as an expression is, a call that begins it and
/// the calls after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    id: StepId,
    call: Call,
    methods: Vec<Call>,
}

impl Step {
    /// The step `id` that makes `call`, which is a method of a lazy frame or a function of tables
    /// that gives a table.
    ///
    /// # Errors
    ///
    /// When the call's entry is neither a method of a lazy frame nor a function of tables, or it
    /// groups, which needs the calls that finish it: see [`with_methods`](Self::with_methods).
    pub fn new(id: StepId, call: Call) -> Result<Self, DocumentRefusal> {
        Self::with_methods(id, call, Vec::new())
    }

    /// The step `id` that makes `call` and the calls in `methods` after it, which are calls on a
    /// group by, which only a call that groups gives: no call follows another call that begins a
    /// step.
    ///
    /// # Errors
    ///
    /// When the call's entry is neither a method of a lazy frame nor a function of tables, a call
    /// in `methods` is not a call of a group by, those calls do not follow one another as Python's
    /// calls do, with at most one `having` and then exactly one call that finishes the
    /// grouping, or the grouping is not finished. The `Location` is that call, or the last call
    /// when the step stops before it is finished.
    pub fn with_methods(
        id: StepId,
        call: Call,
        methods: Vec<Call>,
    ) -> Result<Self, DocumentRefusal> {
        let entry = checked_entry(&call)?;
        check_position(CallPosition::Step, entry).map_err(DocumentRefusal::new)?;
        let mut stage = GroupStage::from_step_call(entry);
        for (at, method) in methods.iter().enumerate() {
            let refused = |cause| DocumentRefusal::new(cause).under(Segment::Method(at));
            let entry = checked_entry(method).map_err(|error| error.under(Segment::Method(at)))?;
            check_position(CallPosition::Grouped, entry).map_err(refused)?;
            stage = stage.after(entry).map_err(|needed| {
                refused(Cause::OutOfOrder {
                    entry: entry.id().as_str(),
                    needs: needed.name(),
                    found: stage.name(),
                })
            })?;
        }
        if stage.is_unfinished() {
            let last = methods
                .len()
                .checked_sub(1)
                .map_or_else(Vec::new, |at| vec![Segment::Method(at)]);
            return Err(DocumentRefusal::new(Cause::UnfinishedGrouping {
                found: stage.name(),
            })
            .under_all(last));
        }
        Ok(Self { id, call, methods })
    }

    /// The step's name.
    #[must_use]
    pub const fn id(&self) -> &StepId {
        &self.id
    }

    /// What the step does, or, for a step that groups, the call that groups.
    #[must_use]
    pub const fn call(&self) -> &Call {
        &self.call
    }

    /// The calls on a group by that follow the call of a step that groups, in order, and no call
    /// for any other step.
    #[must_use]
    pub fn methods(&self) -> &[Call] {
        &self.methods
    }

    /// The calls of the step, in the order they are made: the call that begins it and then the
    /// calls on its group by.
    pub fn calls(&self) -> impl Iterator<Item = &Call> {
        std::iter::once(&self.call).chain(&self.methods)
    }
}

/// The reader of a start: a call of a reader entry, with an identifier of its own, which no step
/// of the query has.
#[derive(Debug, Clone, PartialEq)]
pub struct Reader {
    id: StepId,
    call: Call,
}

impl Reader {
    /// The reader `id` that reads by `call`.
    ///
    /// The path that the call names is judged when the query runs, by
    /// [`reader_file`](super::reader_file), and not here.
    ///
    /// # Errors
    ///
    /// When the call calls no reader entry of the catalogue, or it refuses the arguments. The
    /// `Location` is relative to the start.
    pub fn new(id: StepId, call: Call) -> Result<Self, DocumentRefusal> {
        let entry = checked_entry(&call)?;
        check_position(CallPosition::Reader, entry).map_err(DocumentRefusal::new)?;
        Ok(Self { id, call })
    }

    /// The reader's identifier.
    #[must_use]
    pub const fn id(&self) -> &StepId {
        &self.id
    }

    /// The call that reads.
    #[must_use]
    pub const fn call(&self) -> &Call {
        &self.call
    }
}

/// The writer of a query: a call of a writer entry, with an identifier of its own, which no step
/// and no reader of the query has. The writer is the end of the query. It writes the table of the
/// last step to a file, and changes no row of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Writer {
    id: StepId,
    call: Call,
}

impl Writer {
    /// The writer `id` that writes by `call`.
    ///
    /// The path that the call names, the other arguments of the call and the table are judged by
    /// [`writer_file`](super::writer_file), and not here.
    ///
    /// # Errors
    ///
    /// When the call calls no writer entry of the catalogue, or it refuses the arguments. The
    /// `Location` is relative to the writer.
    pub fn new(id: StepId, call: Call) -> Result<Self, DocumentRefusal> {
        let entry = checked_entry(&call)?;
        check_position(CallPosition::Writer, entry).map_err(DocumentRefusal::new)?;
        Ok(Self { id, call })
    }

    /// The writer's identifier.
    #[must_use]
    pub const fn id(&self) -> &StepId {
        &self.id
    }

    /// The call that writes.
    #[must_use]
    pub const fn call(&self) -> &Call {
        &self.call
    }
}

/// What a query starts from: what gives the table of its first step.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Start {
    /// The table that is connected to what holds the query. A document writes no `start` for it.
    #[default]
    ConnectedTable,
    /// An empty table, of zero columns and zero rows, as `pl.LazyFrame()` gives.
    Empty,
    /// The table that a reader of a file gives.
    Reader(Reader),
}

/// A query: a [`Start`], a list of steps and, where it ends in one, a [`Writer`]. Each step builds
/// on the table the one before gives, the first on the table of the start. A run takes that table
/// as its source, so the document itself reads no start to run. The table of the query is that of
/// the last step, and the writer writes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    start: Start,
    steps: Vec<Step>,
    writer: Option<Writer>,
}

impl Document {
    /// The document of `steps` on the connected table. [`with_start`](Self::with_start) gives it
    /// another start.
    ///
    /// # Errors
    ///
    /// When two steps have the same identifier, or a step would be written
    /// with arrays and objects nested deeper than [`MAX_NESTING`] allows
    /// inside the document. The `Location` is the later step, or the deep one.
    pub fn new(steps: Vec<Step>) -> Result<Self, DocumentRefusal> {
        for (at, step) in steps.iter().enumerate() {
            // The document's object and its `steps` array are open around the step.
            if write::depth_within(step, MAX_NESTING - 2).is_none() {
                return Err(DocumentRefusal::at(
                    Location::of_step(at, Some(step.id.clone())),
                    Cause::TooDeep,
                ));
            }
            if steps[..at].iter().any(|before| before.id == step.id) {
                return Err(DocumentRefusal::at(
                    Location::of_step(at, Some(step.id.clone())),
                    Cause::DuplicateStep(step.id.clone()),
                ));
            }
        }
        Ok(Self {
            start: Start::default(),
            steps,
            writer: None,
        })
    }

    /// The same steps and writer, starting from `start`.
    ///
    /// # Errors
    ///
    /// When a step or the writer has the identifier of the reader of `start`. The `Location` is
    /// that step, or the writer.
    pub fn with_start(&self, start: Start) -> Result<Self, DocumentRefusal> {
        if let Start::Reader(reader) = &start {
            if let Some(at) = self.steps.iter().position(|step| step.id == reader.id) {
                return Err(DocumentRefusal::at(
                    Location::of_step(at, Some(reader.id.clone())),
                    Cause::DuplicateStep(reader.id.clone()),
                ));
            }
            if self
                .writer
                .as_ref()
                .is_some_and(|writer| writer.id == reader.id)
            {
                return Err(DocumentRefusal::at(
                    Location::of_writer(),
                    Cause::DuplicateStep(reader.id.clone()),
                ));
            }
        }
        Ok(Self {
            start,
            steps: self.steps.clone(),
            writer: self.writer.clone(),
        })
    }

    /// The same start and steps, ending in `writer`, or in no writer for `None`.
    ///
    /// # Errors
    ///
    /// When a step or the reader of the start has the identifier of `writer`. The `Location` is
    /// the writer.
    pub fn with_writer(&self, writer: Option<Writer>) -> Result<Self, DocumentRefusal> {
        if let Some(writer) = &writer
            && (self.steps.iter().any(|step| step.id == writer.id)
                || matches!(&self.start, Start::Reader(reader) if reader.id == writer.id))
        {
            return Err(DocumentRefusal::at(
                Location::of_writer(),
                Cause::DuplicateStep(writer.id.clone()),
            ));
        }
        Ok(Self {
            start: self.start.clone(),
            steps: self.steps.clone(),
            writer,
        })
    }

    /// The same start and steps without the writer: what decides the table of the query.
    #[must_use]
    pub fn without_writer(&self) -> Self {
        Self {
            start: self.start.clone(),
            steps: self.steps.clone(),
            writer: None,
        }
    }

    /// The writer that the query ends in.
    #[must_use]
    pub const fn writer(&self) -> Option<&Writer> {
        self.writer.as_ref()
    }

    /// What the query starts from.
    #[must_use]
    pub const fn start(&self) -> &Start {
        &self.start
    }

    /// The document of `steps` with this document's start and writer, as an edit of the steps
    /// gives it.
    ///
    /// # Errors
    ///
    /// As [`new`](Self::new), and when a step has the identifier of the reader or of the writer.
    pub(super) fn with_steps(&self, steps: Vec<Step>) -> Result<Self, DocumentRefusal> {
        Self::new(steps)?
            .with_start(self.start.clone())?
            .with_writer(self.writer.clone())
    }

    /// The steps, in the order they run.
    #[must_use]
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
}

/// The `Root` that reads the column called `name`: the call `polars.col(name)`.
///
/// # Errors
///
/// When the catalogue has no `polars.col`, or refuses its argument.
pub fn column_root(name: impl Into<String>) -> Result<Root, DocumentRefusal> {
    let call = checked_call(
        function("polars.col")?,
        [("name", Value::Columns(vec![name.into()]))],
    )?;
    Ok(Root::Call(call))
}

/// An expression that reads the column called `name`: `polars.col(name)`.
///
/// # Errors
///
/// When the catalogue has no `polars.col`, or refuses its argument.
pub fn column_expression(name: impl Into<String>) -> Result<Expression, DocumentRefusal> {
    checked_expression(column_root(name)?, Vec::new())
}

/// An expression that is `literal`, the same on every row: `polars.lit`,
/// which gives it the dtype Polars gives a literal of its type.
///
/// # Errors
///
/// When the catalogue has no `polars.lit`, or the literal is a float that
/// is not finite.
pub fn literal_expression(literal: &Literal) -> Result<Expression, DocumentRefusal> {
    let call = checked_call(
        function("polars.lit")?,
        [(
            "value",
            value_from_literal(literal, Kind::Value(ValueType::Any)),
        )],
    )?;
    checked_expression(Root::Call(call), Vec::new())
}

/// The argument for a parameter of `kind` that holds `literal`, as that
/// `Kind` holds it: an integer or a float for a parameter that takes one, and a string
/// as a duration, a pattern, a time zone, a path or a plain string, as the
/// parameter's `Kind` says. A Boolean is a Boolean and a list is the list of its items. An
/// integer that no `f64` holds exactly is not rounded: it stays an integer, which
/// [`checked_call`] refuses for a float parameter. Whether the `Kind` takes the argument is
/// for [`checked_call`] to say.
#[must_use]
pub fn value_from_literal(literal: &Literal, kind: Kind) -> Value {
    match (literal, kind) {
        // An integer given to a float parameter is the float it names, unless no `f64` is
        // it: it is left an integer, which the parameter refuses, and not rounded.
        (Literal::Integer(value), Kind::Value(ValueType::Float)) => {
            let float = *value as f64;
            if float as i128 == i128::from(*value) {
                Value::Float(float)
            } else {
                Value::Integer(*value)
            }
        }
        (Literal::Integer(value), _) => Value::Integer(*value),
        (Literal::Float(value), _) => Value::Float(*value),
        (Literal::String(string), Kind::Duration) => Value::Duration(string.clone()),
        (Literal::String(string), Kind::Pattern) => Value::Pattern(string.clone()),
        (Literal::String(string), Kind::TimeZone) => Value::TimeZone(Some(string.clone())),
        (Literal::String(string), Kind::Path) => Value::Path(string.clone()),
        (Literal::String(string), Kind::Field) => Value::Field(string.clone()),
        (Literal::String(string), _) => Value::String(string.clone()),
        (Literal::Boolean(boolean), _) => Value::Boolean(Some(*boolean)),
        // A list holds integers, floats, strings and Booleans, each as a value of any type holds
        // it.
        (Literal::List(items), _) => Value::List(
            items
                .iter()
                .map(|item| value_from_literal(item, Kind::Value(ValueType::Any)))
                .collect(),
        ),
    }
}

/// The entry `id`, which the catalogue has, as a refusal says where it does
/// not.
pub(super) fn function(id: &str) -> Result<&'static Entry, DocumentRefusal> {
    dageist_catalog::entry(id)
        .ok_or_else(|| DocumentRefusal::new(Cause::UnknownEntry(id.to_owned())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_calls_admitted_to_steps_refuse_unknown_entries_at_their_position() {
        let step = || StepId::new("select").expect("nonempty step ID");
        let unknown = || Call::from_parts("polars.unknown_test_call", Vec::new());
        let root = Step::new(step(), unknown()).expect_err("unknown step call is refused");
        assert!(
            matches!(root.cause(), Cause::UnknownEntry(id) if id == "polars.unknown_test_call")
        );
        assert!(root.location().path().is_empty());

        let expression = Expression::from_parts(Root::Call(unknown()), Vec::new());
        let select = Call::from_parts(
            "LazyFrame.select",
            vec![NamedArgument::new(
                "exprs",
                Value::List(vec![Value::Expression(expression)]),
            )],
        );
        let nested = Step::new(step(), select).expect_err("unknown nested call is refused");
        assert!(
            matches!(nested.cause(), Cause::UnknownEntry(id) if id == "polars.unknown_test_call")
        );
        assert_eq!(
            nested.location().path(),
            &[
                Segment::Parameter("exprs".to_owned()),
                Segment::Item(0),
                Segment::Root,
            ],
        );
    }

    #[test]
    fn checked_calls_refuse_argument_shapes_before_nonfinite_floats() {
        let lit = function("polars.lit").expect("literal catalogue entry");
        let refused = checked_call(
            lit,
            [
                ("value", Value::Float(f64::INFINITY)),
                ("unknown", Value::Integer(1)),
            ],
        )
        .expect_err("argument shape is checked before numeric finiteness");
        assert!(matches!(refused.cause(), Cause::Arguments(_)));
        assert_eq!(
            refused.location().path(),
            &[Segment::Parameter("unknown".to_owned())]
        );

        let refused = checked_call(lit, [("value", Value::Float(f64::INFINITY))])
            .expect_err("nonfinite float is refused after its shape is accepted");
        assert!(matches!(refused.cause(), Cause::NotFinite));
        assert_eq!(
            refused.location().path(),
            &[Segment::Parameter("value".to_owned())]
        );
    }
}
