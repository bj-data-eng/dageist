//! Following a `Location` down through a step, and rebuilding what lies on the way.
//!
//! No function here changes a document: each call, expression and step on the way
//! to the `Location` is made again with its constructor, so that what an edit
//! builds is checked as it is built. A `Location` is followed one segment at a
//! time. A parameter segment goes from a call to the argument it was given; an
//! item, key or value segment goes into a list or pairs; the `Segment::Root`
//! and `Segment::Method` segments go from an expression to a call of it.

use super::super::defaults::{items_of, key_offset};
use super::super::error::{DocumentRefusal, Location, Segment};
use super::super::model::{admitted_entry, checked_call, checked_expression};
use super::error::{EditError, EditProblem, Thing, Wanted};
use super::starting::default_value;
use dageist_catalog::call::one_boolean_applies_to_every_key;
use dageist_catalog::{ListItems, Parameter, Shape};
use dageist_engine_contract::{Call, Root, Value};

/// An edit that could not be made, before it is given the `Location` it was made
/// at.
#[derive(Debug)]
pub(super) struct Fault {
    /// How many segments of the way the edit followed, counted from the node
    /// the fault was made at, before the one that failed.
    depth: usize,
    /// More of the way, from the model's own refusal.
    relative: Vec<Segment>,
    problem: EditProblem,
}

impl Fault {
    /// A fault at the node the edit has come to.
    pub(super) const fn here(problem: EditProblem) -> Self {
        Self::beyond(0, problem)
    }

    /// A fault `more` segments further than the node the edit has come to.
    pub(super) const fn beyond(more: usize, problem: EditProblem) -> Self {
        Self {
            depth: more,
            relative: Vec::new(),
            problem,
        }
    }

    /// A fault at a part inside the node the edit has come to, named by the way
    /// from it.
    pub(super) const fn inside(relative: Vec<Segment>, problem: EditProblem) -> Self {
        Self {
            depth: 0,
            relative,
            problem,
        }
    }

    /// A refusal of the model, of the node the edit has come to.
    pub(super) fn refused(refusal: DocumentRefusal) -> Self {
        let (location, cause) = refusal.into_parts();
        Self {
            depth: 0,
            relative: location.path().to_vec(),
            problem: EditProblem::Refused(cause),
        }
    }

    /// The same fault, `by` segments further down, for the node it was made at
    /// is `by` segments in.
    pub(super) const fn shifted(mut self, by: usize) -> Self {
        self.depth += by;
        self
    }

    /// The error for an edit at `location`: the `Location` as far as the edit followed
    /// it, then the way inside that the model's refusal gives.
    pub(super) fn at(self, location: &Location) -> EditError {
        let mut here = Location::of_step(
            location.step_index().unwrap_or_default(),
            location.step_id().cloned(),
        );
        for segment in location.path().iter().take(self.depth) {
            here = here.then(segment.clone());
        }
        for segment in self.relative {
            here = here.then(segment);
        }
        EditError::new(here, self.problem)
    }
}

/// What an edit does where the way ends: to the call there, or to the value.
pub(super) enum Leaf<'a> {
    /// The `Location` ends at a call: the step's own, the root of an expression or
    /// one of its methods. The edit makes the call again.
    Call(&'a dyn Fn(&Call) -> Result<Call, Fault>),
    /// The `Location` ends at an argument, or a part of one. The edit makes it
    /// again.
    Value(&'a dyn Fn(&Value) -> Result<Value, Fault>),
}

/// `call` with the argument for `parameter` set to `value`, or taken away when
/// that is `None`, as [`with_named_argument_alone`] does, and the values that a parameter holds
/// for each key kept with their keys when this changes how many keys `parameter` holds.
///
/// A list literal as `polars.lit` alone, given to a parameter that takes a list of such values
/// itself, as the indices of a gather and the edges of a histogram do, is held as that list: the
/// parameter takes the list and refuses the literal, which is a list as a value is.
///
/// The values lie in the order of the keys, which are those of the parameter the values
/// are for and then those of the starred parameter after it. Where `parameter` is one of
/// the two, the values of its keys are the stretch of them that begins where its keys
/// do: a new key holds the parameter's default, those of keys that are gone go, and the
/// values of the keys of the other stay where they were. One value for every key stays
/// as it is, and so does a list of one that applies to every key, as `set_sorted` takes it.
///
/// A list of values that does not have as many values as there are keys is not made right:
/// the stretch of the keys that changed is taken as far as the list goes, and what lies
/// beyond it stays, a stray value included. A list that ends before the stretch begins is
/// left as it is, and no value is made up for it.
pub(super) fn with_named_argument(
    call: &Call,
    parameter: &str,
    value: Option<Value>,
) -> Result<Call, Fault> {
    let value = value.map(|value| held_as_the_list(call, parameter, value));
    let mut made = with_named_argument_alone(call, parameter, value)?;
    let entry = admitted_entry(call);
    for follower in entry.parameters() {
        let Shape::PerItem(of) = follower.shape() else {
            continue;
        };
        let Some(offset) = key_offset(call, entry, of, parameter) else {
            continue;
        };
        let (was, now) = (items_of(call, parameter), items_of(&made, parameter));
        if was == now || one_boolean_applies_to_every_key(call, entry, follower) {
            continue;
        }
        let Some(Value::List(values)) = made.argument(follower.name()) else {
            continue;
        };
        let Some(default) = default_value(follower) else {
            continue;
        };
        // The values end before those of the keys that changed begin.
        if values.len() < offset {
            continue;
        }
        let end = (offset + was).min(values.len());
        let mut own = values[offset..end].to_vec();
        own.resize(now, default);
        let mut spliced = values[..offset].to_vec();
        spliced.extend(own);
        spliced.extend_from_slice(&values[end..]);
        made = with_named_argument_alone(&made, follower.name(), Some(Value::List(spliced)))?;
    }
    Ok(made)
}

/// `call` with the argument for `parameter` set to `value`, or taken away when
/// that is `None`. A new argument goes where the entry's parameters put it,
/// among the ones already given. No other argument changes.
pub(super) fn with_named_argument_alone(
    call: &Call,
    parameter: &str,
    value: Option<Value>,
) -> Result<Call, Fault> {
    let entry = admitted_entry(call);
    let rank = |name: &str| {
        entry
            .parameters()
            .iter()
            .position(|known| known.name() == name)
    };
    let present = call
        .arguments()
        .iter()
        .any(|given| given.parameter() == parameter);
    let mut arguments: Vec<(&str, Value)> = Vec::with_capacity(call.arguments().len() + 1);
    let mut pending = if present { None } else { value.clone() };
    for given in call.arguments() {
        if given.parameter() == parameter {
            if let Some(value) = &value {
                arguments.push((parameter, value.clone()));
            }
            continue;
        }
        let comes_later = rank(given.parameter())
            .zip(rank(parameter))
            .is_some_and(|(there, mine)| there > mine);
        if comes_later && let Some(value) = pending.take() {
            arguments.push((parameter, value));
        }
        arguments.push((given.parameter(), given.value().clone()));
    }
    if let Some(value) = pending {
        arguments.push((parameter, value));
    }
    checked_call(entry, arguments).map_err(Fault::refused)
}

/// `call` made again with `leaf` applied where `path` ends. `at` is how many
/// segments of the `Location` were followed to come to `call`.
pub(super) fn rebuild_call(
    call: &Call,
    path: &[Segment],
    at: usize,
    leaf: &Leaf<'_>,
) -> Result<Call, Fault> {
    let Some((segment, rest)) = path.split_first() else {
        return match leaf {
            Leaf::Call(edit) => edit(call).map_err(|fault| fault.shifted(at)),
            Leaf::Value(_) => Err(Fault::here(EditProblem::WrongLocation {
                needs: Wanted::Argument,
                found: Thing::Call,
            })
            .shifted(at)),
        };
    };
    let Segment::Parameter(name) = segment else {
        return Err(Fault::beyond(1, EditProblem::DoesNotFit { found: Thing::Call }).shifted(at));
    };
    let Some(given) = call.argument(name) else {
        return Err(Fault::beyond(1, EditProblem::Absent).shifted(at));
    };
    let value = rebuild_value(given, rest, at + 1, leaf)?;
    with_named_argument(call, name, Some(value)).map_err(|fault| fault.shifted(at))
}

/// `value` made again with `leaf` applied where `path` ends. `at` is how many
/// segments of the `Location` were followed to come to `value`.
pub(super) fn rebuild_value(
    value: &Value,
    path: &[Segment],
    at: usize,
    leaf: &Leaf<'_>,
) -> Result<Value, Fault> {
    let Some((segment, rest)) = path.split_first() else {
        return match leaf {
            Leaf::Value(edit) => edit(value).map_err(|fault| fault.shifted(at)),
            Leaf::Call(_) => Err(Fault::here(EditProblem::WrongLocation {
                needs: Wanted::Call,
                found: Thing::of_value(value),
            })
            .shifted(at)),
        };
    };
    let misfit = || {
        Fault::beyond(
            1,
            EditProblem::DoesNotFit {
                found: Thing::of_value(value),
            },
        )
        .shifted(at)
    };
    let nothing = || Fault::beyond(1, EditProblem::Absent).shifted(at);
    match (segment, value) {
        (Segment::Item(index), Value::List(items)) => {
            let item = items.get(*index).ok_or_else(nothing)?;
            let item = rebuild_value(item, rest, at + 1, leaf)?;
            let mut items = items.clone();
            if let Some(slot) = items.get_mut(*index) {
                *slot = item;
            }
            Ok(Value::List(items))
        }
        (Segment::Key(index) | Segment::Value(index), Value::Pairs(pairs)) => {
            let (key, entry) = pairs.get(*index).ok_or_else(nothing)?;
            let (key, entry) = if matches!(segment, Segment::Key(_)) {
                (rebuild_value(key, rest, at + 1, leaf)?, entry.clone())
            } else {
                (key.clone(), rebuild_value(entry, rest, at + 1, leaf)?)
            };
            let mut pairs = pairs.clone();
            if let Some(slot) = pairs.get_mut(*index) {
                *slot = (key, entry);
            }
            Ok(Value::Pairs(pairs))
        }
        (Segment::Root, Value::Expression(expression)) => {
            let Root::Call(root) = expression.root() else {
                return Err(Fault::beyond(
                    1,
                    EditProblem::DoesNotFit {
                        found: Thing::ExpressionWithoutCall,
                    },
                )
                .shifted(at));
            };
            let root = rebuild_call(root, rest, at + 1, leaf)?;
            checked_expression(Root::Call(root), expression.methods().to_vec())
                .map(Value::Expression)
                .map_err(|refusal| Fault::refused(refusal).shifted(at))
        }
        (Segment::Method(index), Value::Expression(expression)) => {
            let method = expression.methods().get(*index).ok_or_else(nothing)?;
            let method = rebuild_call(method, rest, at + 1, leaf)?;
            let mut methods = expression.methods().to_vec();
            if let Some(slot) = methods.get_mut(*index) {
                *slot = method;
            }
            checked_expression(expression.root().clone(), methods)
                .map(Value::Expression)
                .map_err(|refusal| Fault::refused(refusal).shifted(at))
        }
        _ => Err(misfit()),
    }
}

/// `value` as `parameter` of `call` holds it: the list of values itself where `value` is
/// `polars.lit` of one alone and the parameter takes such a list, and `value` otherwise. A list
/// of integers is taken where it holds a value, and a numeric list, of integers, floats and nulls,
/// also where it is empty.
fn held_as_the_list(call: &Call, parameter: &str, value: Value) -> Value {
    let Some(held) = admitted_entry(call)
        .parameters()
        .iter()
        .find(|known| known.name() == parameter)
        .and_then(Parameter::list_items)
    else {
        return value;
    };
    let takes = |item: &Value| match held {
        ListItems::Integers => matches!(item, Value::Integer(_)),
        ListItems::Numeric => matches!(
            item,
            Value::Integer(_) | Value::Float(_) | Value::Boolean(None)
        ),
    };
    if let Value::Expression(expression) = &value
        && expression.methods().is_empty()
        && let Root::Call(root) = expression.root()
        && root.entry_id() == "polars.lit"
        && root.argument("dtype").is_none()
        && let Some(Value::List(items)) = root.argument("value")
        && (!items.is_empty() || held == ListItems::Numeric)
        && items.iter().all(takes)
    {
        return Value::List(items.clone());
    }
    value
}
