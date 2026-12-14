//! The step document as a value: steps, the calls they are made of, and the
//! arguments of those calls.
//!
//! Each step has been checked on the way in, whether it was read from
//! text or put together in code: an entry stands only where it can, its
//! arguments fit the entry's parameters, and the links of a
//! condition follow one another in the order Polars needs. What can only be
//! known with tables, such as whether a column exists, is left to running the
//! document.

use dageist_catalog::call::{ConditionStage, GroupStage, first_non_finite, validate_givens};
use dageist_catalog::{ArgumentError, ArgumentPart, Entry, Kind, ValueType};

use crate::allowed::Literal;

use super::error::{CallPosition, Cause, DocumentRefusal, Place, Segment};
use super::{MAX_NESTING, write};

use dageist_engine_contract::{Call, Expression, Given, Start, StepId, Value};

/// A use of `entry` with arguments given by parameter name.
///
/// # Errors
///
/// When an argument is unknown, repeated or does not fit its parameter,
/// a number is not finite, or a nested expression is refused. The place
/// can include an item or a pair entry.
pub fn checked_call<'a>(
    entry: &'static Entry,
    arguments: impl IntoIterator<Item = (&'a str, Value)>,
) -> Result<Call, DocumentRefusal> {
    let call = Call::from_parts(
        entry.id().as_str(),
        arguments
            .into_iter()
            .map(|(name, value)| Given::new(name, value))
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
    validate_givens(entry, call.arguments()).map_err(refused_argument)?;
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
        Value::Expression(expression) => check_expression(expression.start(), expression.links())?,
        Value::Many(items) => {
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
        Err(Cause::WrongPlace {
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
    /// from the step to the start of the expression that is one: `None` when
    /// the step holds none.
    #[must_use]
    pub fn first_hole(&self) -> Option<Vec<Segment>> {
        let mut path = Vec::new();
        if hole_in_call(self.call(), &mut path) {
            return Some(path);
        }
        for (at, link) in self.links().iter().enumerate() {
            path.push(Segment::Link(at));
            if hole_in_call(link, &mut path) {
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

fn hole_in_value(value: &Value, path: &mut Vec<Segment>) -> bool {
    match value {
        Value::Expression(expression) => hole_in_expression(expression, path),
        Value::Many(items) => items.iter().enumerate().any(|(at, item)| {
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
    path.push(Segment::Start);
    match expression.start() {
        Start::Hole => return true,
        Start::Call(start) if hole_in_call(start, path) => return true,
        Start::Call(_) | Start::Input(_) => {}
    }
    path.pop();
    for (at, link) in expression.links().iter().enumerate() {
        path.push(Segment::Link(at));
        if hole_in_call(link, path) {
            return true;
        }
        path.pop();
    }
    false
}

/// The chain that starts with `start` and continues with `links`.
///
/// # Errors
///
/// When a call or its arguments are refused, a link of a condition does not
/// follow what comes before it, or the chain ends in a condition that
/// still lacks its `then`. The place is the start or the link.
pub fn checked_expression(start: Start, links: Vec<Call>) -> Result<Expression, DocumentRefusal> {
    check_expression(&start, &links)?;
    Ok(Expression::from_parts(start, links))
}

fn check_expression(start: &Start, links: &[Call]) -> Result<(), DocumentRefusal> {
    let start_entry = match start {
        Start::Input(_) | Start::Hole => None,
        Start::Call(call) => {
            let entry = checked_entry(call).map_err(|error| error.under(Segment::Start))?;
            check_position(CallPosition::Start, entry)
                .map_err(|cause| DocumentRefusal::new(cause).under(Segment::Start))?;
            Some(entry)
        }
    };
    let mut stage = ConditionStage::from_start(start_entry);
    for (at, link) in links.iter().enumerate() {
        let refused = |cause| DocumentRefusal::new(cause).under(Segment::Link(at));
        let entry = checked_entry(link).map_err(|error| error.under(Segment::Link(at)))?;
        check_position(CallPosition::Link, entry).map_err(refused)?;
        stage = stage.after(entry).map_err(|need| {
            refused(Cause::OutOfOrder {
                entry: entry.id().as_str(),
                needs: need.name(),
                found: stage.name(),
            })
        })?;
    }
    if stage.needs_then() {
        let last = links
            .len()
            .checked_sub(1)
            .map_or(Segment::Start, Segment::Link);
        return Err(DocumentRefusal::new(Cause::UnfinishedCondition { needs: "then" }).under(last));
    }
    Ok(())
}

/// One step of the document: a method of a lazy frame, under a name, and, where the method is
/// `group_by`, which gives a group by and not a table, the calls on the group by that follow it:
/// at most one `having`, then exactly one call that finishes the grouping in a table. A step is
/// held as an expression is, a call that starts it and the links after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    id: StepId,
    call: Call,
    links: Vec<Call>,
}

impl Step {
    /// The step `id` that makes `call`, which is a method of a lazy frame that gives a table.
    ///
    /// # Errors
    ///
    /// When the call's entry is not a method of a lazy frame, or it is `group_by`, which needs
    /// the calls that finish it: see [`chain`](Self::chain).
    pub fn new(id: StepId, call: Call) -> Result<Self, DocumentRefusal> {
        Self::chain(id, call, Vec::new())
    }

    /// The step `id` that makes `call` and the `links` after it. The links are the calls on a group
    /// by, which only `group_by` gives: none follow another method of a lazy frame.
    ///
    /// # Errors
    ///
    /// When the call's entry is not a method of a lazy frame, a link is not a call of a group by,
    /// the links do not follow one another as Python's calls do, with at most one `having` and then
    /// exactly one call that finishes the grouping, or `group_by` is not finished. The place is the
    /// link, or the last link when the chain stops before it is finished.
    pub fn chain(id: StepId, call: Call, links: Vec<Call>) -> Result<Self, DocumentRefusal> {
        let entry = checked_entry(&call)?;
        check_position(CallPosition::Step, entry).map_err(DocumentRefusal::new)?;
        let mut stage = GroupStage::from_start(entry);
        for (at, link) in links.iter().enumerate() {
            let refused = |cause| DocumentRefusal::new(cause).under(Segment::Link(at));
            let entry = checked_entry(link).map_err(|error| error.under(Segment::Link(at)))?;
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
            let last = links
                .len()
                .checked_sub(1)
                .map_or_else(Vec::new, |at| vec![Segment::Link(at)]);
            return Err(DocumentRefusal::new(Cause::UnfinishedGrouping {
                found: stage.name(),
            })
            .under_all(last));
        }
        Ok(Self { id, call, links })
    }

    /// The step's name.
    #[must_use]
    pub const fn id(&self) -> &StepId {
        &self.id
    }

    /// What the step does, or, for a step that groups, what it starts with: `group_by`.
    #[must_use]
    pub const fn call(&self) -> &Call {
        &self.call
    }

    /// The calls on a group by that follow the call of a step that groups, in order, and none for
    /// any other step.
    #[must_use]
    pub fn links(&self) -> &[Call] {
        &self.links
    }

    /// The calls of the step, in the order they are made: the call that starts it and then its links.
    pub fn calls(&self) -> impl Iterator<Item = &Call> {
        std::iter::once(&self.call).chain(&self.links)
    }
}

/// A list of steps, each building on the table the one before gives, the
/// first on the table the document is run on.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    steps: Vec<Step>,
}

impl Document {
    /// The document of `steps`.
    ///
    /// # Errors
    ///
    /// When two steps have the same identifier, or a step would be written
    /// with arrays and objects nested deeper than [`MAX_NESTING`] allows
    /// inside the document. The place is the later step, or the deep one.
    pub fn new(steps: Vec<Step>) -> Result<Self, DocumentRefusal> {
        for (at, step) in steps.iter().enumerate() {
            // The document's object and its `steps` array are open around the step.
            if write::depth_within(step, MAX_NESTING - 2).is_none() {
                return Err(DocumentRefusal::at(
                    Place::of_step(at, Some(step.id.clone())),
                    Cause::TooDeep,
                ));
            }
            if steps[..at].iter().any(|before| before.id == step.id) {
                return Err(DocumentRefusal::at(
                    Place::of_step(at, Some(step.id.clone())),
                    Cause::DuplicateStep(step.id.clone()),
                ));
            }
        }
        Ok(Self { steps })
    }

    /// The steps, in the order they run.
    #[must_use]
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
}

/// The start that reads the column called `name`: the call `polars.col(name)`.
///
/// # Errors
///
/// When the catalogue has no `polars.col`, or refuses its argument.
pub fn field_start(name: impl Into<String>) -> Result<Start, DocumentRefusal> {
    let call = checked_call(
        function("polars.col")?,
        [("name", Value::Columns(vec![name.into()]))],
    )?;
    Ok(Start::Call(call))
}

/// An expression that reads the column called `name`: `polars.col(name)`.
///
/// # Errors
///
/// When the catalogue has no `polars.col`, or refuses its argument.
pub fn field_expression(name: impl Into<String>) -> Result<Expression, DocumentRefusal> {
    checked_expression(field_start(name)?, Vec::new())
}

/// An expression that is `literal`, the same on every row: `polars.lit`,
/// which gives it the dtype Polars gives a literal of its kind.
///
/// # Errors
///
/// When the catalogue has no `polars.lit`, or the literal is a number that
/// is not finite.
pub fn literal_expression(literal: &Literal) -> Result<Expression, DocumentRefusal> {
    let call = checked_call(
        function("polars.lit")?,
        [(
            "value",
            value_from_literal(literal, Kind::Value(ValueType::Any)),
        )],
    )?;
    checked_expression(Start::Call(call), Vec::new())
}

/// The argument for a parameter of `kind` that holds `literal`, as the
/// kind holds it: a number for a parameter that takes a number, and text
/// as a duration, a pattern, a time zone, a path or plain text, as the
/// parameter's kind says. A flag is a flag and a list is the list of its items. A whole number that no number holds exactly is
/// not rounded: it stays a whole number, which [`checked_call`] refuses for a
/// parameter of numbers. Whether the kind takes the argument is for
/// [`checked_call`] to say.
#[must_use]
pub fn value_from_literal(literal: &Literal, kind: Kind) -> Value {
    match (literal, kind) {
        // A whole number given to a parameter of numbers is the number it names, unless no
        // number is it: it is left whole, which the parameter refuses, and not rounded.
        (Literal::Integer(value), Kind::Value(ValueType::Float)) => {
            let number = *value as f64;
            if number as i128 == i128::from(*value) {
                Value::Float(number)
            } else {
                Value::Integer(*value)
            }
        }
        (Literal::Integer(value), _) => Value::Integer(*value),
        (Literal::Float(value), _) => Value::Float(*value),
        (Literal::String(text), Kind::Duration) => Value::Duration(text.clone()),
        (Literal::String(text), Kind::Pattern) => Value::Pattern(text.clone()),
        (Literal::String(text), Kind::TimeZone) => Value::TimeZone(Some(text.clone())),
        (Literal::String(text), Kind::Path) => Value::Path(text.clone()),
        (Literal::String(text), Kind::Field) => Value::Field(text.clone()),
        (Literal::String(text), _) => Value::String(text.clone()),
        (Literal::Flag(flag), _) => Value::Flag(Some(*flag)),
        // A list holds numbers, texts and flags, each as a value of any type holds it.
        (Literal::List(items), _) => Value::Many(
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
    fn raw_calls_admitted_to_steps_refuse_unknown_entries_at_their_place() {
        let step = || StepId::new("select").expect("nonempty step ID");
        let unknown = || Call::from_parts("polars.unknown_test_call", Vec::new());
        let root = Step::new(step(), unknown()).expect_err("unknown step call is refused");
        assert!(
            matches!(root.cause(), Cause::UnknownEntry(id) if id == "polars.unknown_test_call")
        );
        assert!(root.place().path().is_empty());

        let expression = Expression::from_parts(Start::Call(unknown()), Vec::new());
        let select = Call::from_parts(
            "LazyFrame.select",
            vec![Given::new(
                "exprs",
                Value::Many(vec![Value::Expression(expression)]),
            )],
        );
        let nested = Step::new(step(), select).expect_err("unknown nested call is refused");
        assert!(
            matches!(nested.cause(), Cause::UnknownEntry(id) if id == "polars.unknown_test_call")
        );
        assert_eq!(
            nested.place().path(),
            &[
                Segment::Parameter("exprs".to_owned()),
                Segment::Item(0),
                Segment::Start,
            ],
        );
    }

    #[test]
    fn checked_calls_refuse_argument_shapes_before_nonfinite_numbers() {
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
            refused.place().path(),
            &[Segment::Parameter("unknown".to_owned())]
        );

        let refused = checked_call(lit, [("value", Value::Float(f64::INFINITY))])
            .expect_err("nonfinite number is refused after its shape is accepted");
        assert!(matches!(refused.cause(), Cause::NotFinite));
        assert_eq!(
            refused.place().path(),
            &[Segment::Parameter("value".to_owned())]
        );
    }
}
