//! Edits of a condition's groups and cases.
//!
//! A group is a call of `polars.any_horizontal` or `polars.all_horizontal` that holds a
//! list of conditions of its own: any one of them is enough, or all of them are needed. It
//! stands as an item of a list of conditions, as a filter's `predicates` or a `when`'s, and
//! its own list is its `exprs`. A case of a condition is a `when` and a `then` after the
//! first; the first case is the `when` at the root of the expression.
//!
//! The `Location` of a list is the way to the argument of its parameter, and the `Location` of an
//! item that of the list and one more segment. The `Location` of a group, or of a condition, is
//! that of the expression that holds it.

use dageist_engine_contract::{Call, Expression, Root, Value};

use super::super::error::{Location, Segment};
use super::super::model::{
    Document, admitted_entry, check_position, checked_call, checked_expression, function,
};
use super::arguments::{split, wrong_location};
use super::error::{EditError, EditProblem, Wanted};
use super::path::{Fault, Leaf, with_named_argument};
use super::starting::started_predicate;
use super::steps::entry_named;
use crate::document::error::CallPosition;
use dageist_catalog::Entry;

/// The functions that make a group of conditions.
const GROUPS: [&str; 2] = ["polars.any_horizontal", "polars.all_horizontal"];

/// The parameter of a group that holds its conditions.
const CONDITIONS: &str = "exprs";

/// The root of a condition.
const WHEN: &str = "polars.when";

/// The methods that give the value of a case.
const THENS: [&str; 2] = ["When.then", "ChainedWhen.then"];

/// The methods that begin a further case.
const FURTHER_WHENS: [&str; 2] = ["Then.when", "ChainedThen.when"];

/// The methods that end a condition with the value of the cases that did not hold.
const OTHERWISES: [&str; 2] = ["Then.otherwise", "ChainedThen.otherwise"];

impl Document {
    /// The document with a new group of the function `entry` put into the list of conditions at
    /// `list`, as the `at`th item. The group holds one test, as
    /// [`insert_predicate`](Self::insert_predicate) makes one.
    ///
    /// # Errors
    ///
    /// When `entry` is not in the catalogue ([`EditProblem::UnknownEntry`]), makes no group
    /// ([`EditProblem::NotAGroup`]) or cannot be the root of an expression, or the group cannot be
    /// made ([`EditProblem::Refused`]), or as [`insert_item`](Self::insert_item).
    pub fn insert_group(&self, list: &Location, at: usize, entry: &str) -> Result<Self, EditError> {
        let entry = group_entry(entry, list)?;
        let test = started_predicate().map_err(|fault| fault.at(list))?;
        let group = grouped(entry, vec![test]).map_err(|fault| fault.at(list))?;
        self.insert_item(list, at, group)
    }

    /// The document with every item of the list of conditions at `list` made an item of one new
    /// group of the function `entry`, which is then the one item of the list.
    ///
    /// # Errors
    ///
    /// When `entry` is not in the catalogue ([`EditProblem::UnknownEntry`]), makes no group
    /// ([`EditProblem::NotAGroup`]) or cannot be the root of an expression, or the group cannot be
    /// made ([`EditProblem::Refused`]); when the `Location` names no argument
    /// ([`EditProblem::Absent`]) or no list ([`EditProblem::WrongLocation`]), or the list holds
    /// no item to group ([`EditProblem::Absent`]). Whether the items are conditions is the
    /// walk's to judge, as for any other edit.
    pub fn group_items(&self, list: &Location, entry: &str) -> Result<Self, EditError> {
        let entry = group_entry(entry, list)?;
        self.changing_list(list, list, &|held| {
            let Value::List(items) = held else {
                return Err(Fault::here(EditProblem::WrongLocation {
                    needs: Wanted::List,
                    found: super::error::Thing::of_value(held),
                }));
            };
            if items.is_empty() {
                return Err(Fault::here(EditProblem::Absent));
            }
            Ok(Value::List(vec![grouped(entry, items.clone())?]))
        })
    }

    /// The document with the group at `item`, an item of a list of conditions, taken apart: its
    /// own conditions stand in its place, in the list, in the order they had.
    ///
    /// # Errors
    ///
    /// When the `Location` names no item of a list, or the item is no group
    /// ([`EditProblem::NotAGroup`]), or one that has methods after it.
    pub fn ungroup_item(&self, item: &Location) -> Result<Self, EditError> {
        let (list, last) = split(item)?;
        let Segment::Item(at) = last else {
            return Err(wrong_location(
                item,
                Wanted::Item,
                super::error::Thing::of_segment(&last),
            ));
        };
        self.changing_list(item, &list, &|held| {
            let Value::List(items) = held else {
                return Err(Fault::here(EditProblem::WrongLocation {
                    needs: Wanted::List,
                    found: super::error::Thing::of_value(held),
                }));
            };
            let found = items
                .get(at)
                .ok_or_else(|| Fault::beyond(1, EditProblem::Absent))?;
            let Value::Expression(expression) = found else {
                return Err(Fault::beyond(1, EditProblem::NotAGroup { entry: None }));
            };
            let inside = conditions_of(expression).map_err(|fault| fault.shifted(1))?;
            let mut made = items[..at].to_vec();
            made.extend(inside.iter().cloned());
            made.extend_from_slice(&items[at + 1..]);
            Ok(Value::List(made))
        })
    }

    /// The document with the group at `group`, an expression, made a group of the function
    /// `entry` instead, with the conditions it held.
    ///
    /// # Errors
    ///
    /// When `entry` is not in the catalogue ([`EditProblem::UnknownEntry`]), makes no group or
    /// cannot be the root of an expression ([`EditProblem::NotAGroup`], [`EditProblem::Refused`]),
    /// or the expression is no group or one that has methods after it
    /// ([`EditProblem::NotAGroup`]).
    pub fn swap_group(&self, group: &Location, entry: &str) -> Result<Self, EditError> {
        let entry = group_entry(entry, group)?;
        self.with_expression(group, group.path().len(), &|held| {
            let inside = conditions_of(held)?.to_vec();
            grouped_expression(entry, inside)
        })
    }

    /// The document with a further case put into the condition at `condition`, an expression
    /// whose root is `polars.when`, as the `at`th of its further cases, counted from the case
    /// after the first. `at` is the number of further cases to add it at the end, before the
    /// `otherwise`. The case is a test, as [`insert_predicate`](Self::insert_predicate) makes one,
    /// and a value still to be given. The methods of the condition are named again for where
    /// they now stand: a first further case follows `then` with `Then.when`, any other with
    /// `ChainedThen.when`, and the `otherwise` is that of the last case.
    ///
    /// # Errors
    ///
    /// When the `Location` names no expression, the expression is no condition
    /// ([`EditProblem::NotACondition`]), `at` is out of bounds, or the model refuses the result.
    pub fn insert_case(&self, condition: &Location, at: usize) -> Result<Self, EditError> {
        let test = started_predicate().map_err(|fault| fault.at(condition))?;
        self.with_expression(condition, condition.path().len(), &|held| {
            let thens = thens_of(held)?;
            let further = thens.len().saturating_sub(1);
            if at > further {
                return Err(Fault::here(EditProblem::OutOfBounds {
                    index: at,
                    length: further,
                }));
            }
            let after = thens.get(at).map_or(0, |then| then + 1);
            let when = checked_call(
                function(FURTHER_WHENS[0]).map_err(Fault::refused)?,
                [("predicates", Value::List(vec![test.clone()]))],
            )
            .map_err(Fault::refused)?;
            let then = checked_call(
                function(THENS[1]).map_err(Fault::refused)?,
                [("statement", Value::Expression(Expression::hole()))],
            )
            .map_err(Fault::refused)?;
            let mut methods = held.methods().to_vec();
            methods.splice(after..after, [when, then]);
            checked_expression(held.root().clone(), named_for_stage(&methods)?)
                .map_err(Fault::refused)
        })
    }

    /// The document without the `at`th further case of the condition at `condition`, counted
    /// from the case after the first: its test and its value. The methods that follow are named
    /// again for where they now stand, as [`insert_case`](Self::insert_case) names them.
    ///
    /// # Errors
    ///
    /// When the `Location` names no expression, the expression is no condition
    /// ([`EditProblem::NotACondition`]), or it has no such further case
    /// ([`EditProblem::OutOfBounds`]).
    pub fn remove_case(&self, condition: &Location, at: usize) -> Result<Self, EditError> {
        self.with_expression(condition, condition.path().len(), &|held| {
            let thens = thens_of(held)?;
            let further = thens.len().saturating_sub(1);
            let Some(then) = thens.get(at + 1).copied().filter(|_| at < further) else {
                return Err(Fault::here(EditProblem::OutOfBounds {
                    index: at,
                    length: further,
                }));
            };
            let mut methods = held.methods().to_vec();
            // The `when` of the case is the method just before its `then`.
            methods.drain(then - 1..=then);
            checked_expression(held.root().clone(), named_for_stage(&methods)?)
                .map_err(Fault::refused)
        })
    }

    /// The document with the list at `list`, the argument of a parameter, made again by
    /// `change`, as an edit at `location`, which is the list or a part of it.
    fn changing_list(
        &self,
        location: &Location,
        list: &Location,
        change: &dyn Fn(&Value) -> Result<Value, Fault>,
    ) -> Result<Self, EditError> {
        let (parent, last) = split(list)?;
        let Segment::Parameter(name) = last else {
            return Err(wrong_location(
                list,
                Wanted::Parameter,
                super::error::Thing::of_segment(&last),
            ));
        };
        self.edited_at(
            location,
            parent.path().len(),
            &Leaf::Call(&|call| {
                let held = call
                    .argument(&name)
                    .ok_or_else(|| Fault::beyond(1, EditProblem::Absent))?;
                let made = change(held).map_err(|fault| fault.shifted(1))?;
                with_named_argument(call, &name, Some(made))
            }),
        )
    }
}

/// The entry `id`, when it makes a group of conditions.
fn group_entry(id: &str, location: &Location) -> Result<&'static Entry, EditError> {
    let entry = entry_named(id, location)?;
    if !GROUPS.contains(&entry.id().as_str()) {
        return Err(EditError::new(
            location.clone(),
            EditProblem::NotAGroup {
                entry: Some(entry.id().as_str()),
            },
        ));
    }
    check_position(CallPosition::Root, entry)
        .map_err(|cause| EditError::new(location.clone(), EditProblem::Refused(cause)))?;
    Ok(entry)
}

/// The expression that is a group of `entry` holding `conditions`.
fn grouped_expression(entry: &'static Entry, conditions: Vec<Value>) -> Result<Expression, Fault> {
    let call =
        checked_call(entry, [(CONDITIONS, Value::List(conditions))]).map_err(Fault::refused)?;
    checked_expression(Root::Call(call), Vec::new()).map_err(Fault::refused)
}

/// The value that is a group of `entry` holding `conditions`.
fn grouped(entry: &'static Entry, conditions: Vec<Value>) -> Result<Value, Fault> {
    grouped_expression(entry, conditions).map(Value::Expression)
}

/// The conditions a group holds, when `expression` is a group alone: a call of a
/// function that makes one, and no method after it.
fn conditions_of(expression: &Expression) -> Result<&[Value], Fault> {
    let Root::Call(call) = expression.root() else {
        return Err(Fault::here(EditProblem::NotAGroup { entry: None }));
    };
    let entry = admitted_entry(call).id().as_str();
    let not_a_group = || Fault::here(EditProblem::NotAGroup { entry: Some(entry) });
    if !GROUPS.contains(&entry) || !expression.methods().is_empty() {
        return Err(not_a_group());
    }
    match call.argument(CONDITIONS) {
        Some(Value::List(items)) => Ok(items),
        _ => Err(not_a_group()),
    }
}

/// Where the `then` of each case of the condition `expression` is among its methods.
fn thens_of(expression: &Expression) -> Result<Vec<usize>, Fault> {
    let entry = match expression.root() {
        Root::Call(call) => Some(admitted_entry(call).id().as_str()),
        Root::Hole | Root::Input(_) => None,
    };
    if entry != Some(WHEN) {
        return Err(Fault::here(EditProblem::NotACondition { entry }));
    }
    Ok(expression
        .methods()
        .iter()
        .enumerate()
        .filter(|(_, method)| THENS.contains(&method.entry_id()))
        .map(|(at, _)| at)
        .collect())
}

/// What the condition has had so far, as the methods name the next one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The first test has no value yet.
    When,
    /// The first case has its value.
    Then,
    /// A further test has no value yet.
    ChainedWhen,
    /// A further case has its value.
    ChainedThen,
    /// The condition has ended with its `otherwise`.
    Ended,
}

/// `methods` with each method of the condition named for where it stands: the first `then` as
/// `When.then`, a `when` after the first case as `Then.when` and after a further one as
/// `ChainedThen.when`, a `then` of a further case as `ChainedWhen.then`, and the `otherwise` as
/// that of the case before it. What a method holds is kept.
fn named_for_stage(methods: &[Call]) -> Result<Vec<Call>, Fault> {
    let mut stage = Stage::When;
    let mut made = Vec::with_capacity(methods.len());
    for method in methods {
        let id = method.entry_id();
        let (wanted, next) = if THENS.contains(&id) {
            match stage {
                Stage::When => (THENS[0], Stage::Then),
                _ => (THENS[1], Stage::ChainedThen),
            }
        } else if FURTHER_WHENS.contains(&id) {
            match stage {
                Stage::Then => (FURTHER_WHENS[0], Stage::ChainedWhen),
                _ => (FURTHER_WHENS[1], Stage::ChainedWhen),
            }
        } else if OTHERWISES.contains(&id) {
            match stage {
                Stage::Then => (OTHERWISES[0], Stage::Ended),
                _ => (OTHERWISES[1], Stage::Ended),
            }
        } else {
            made.push(method.clone());
            continue;
        };
        if wanted == id {
            made.push(method.clone());
        } else {
            let arguments = method
                .arguments()
                .iter()
                .map(|given| (given.parameter(), given.value().clone()));
            made.push(
                checked_call(function(wanted).map_err(Fault::refused)?, arguments)
                    .map_err(Fault::refused)?,
            );
        }
        stage = next;
    }
    Ok(made)
}
