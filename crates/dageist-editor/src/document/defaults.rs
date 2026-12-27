//! Which arguments are what their parameter holds when it is not given.
//!
//! Python calls a method the same whether a parameter is left out or given its
//! default, so an argument equal to the default says no more than a call
//! without it. Whether it is one is a rule about Polars' defaults, which the
//! engine holds: the step editor shows it.

pub(super) use dageist_catalog::call::{items_of, key_count, starred_after};
use dageist_catalog::{DefaultValue, Entry, Role, Shape};
use dageist_engine_contract::{Call, Expression, Location, Root, Segment, Value};

use super::model::{Step, admitted_entry};

/// Whether the argument given for `parameter` is what the parameter holds
/// when it is not given. A parameter that was not given is not one.
///
/// A Boolean, a numeric value, a string, a choice's word, a duration and a path are
/// when they equal the default, and a Boolean that leaves the choice to Polars
/// is when the default is `None`; a numeric value is one whether it was written with
/// a decimal point or without. An expression is when the parameter counts
/// rows, as `shift`'s `n` does, its default is an integer and the expression
/// is that integer alone, as `polars.lit` makes it. A list or pairs are
/// when they are empty where the default is the empty `*` or `**`
/// parameter. A list of Booleans is when it holds those of a default that is a
/// tuple of Booleans, as `week_mask`'s is. The list a parameter that holds one value for each item
/// of another holds is when it has one value for each of those items and every
/// value is; a list of another length is refused by Polars and is never the
/// default. No other argument is: a column, a dtype and a table never are, and a
/// hole is not given yet.
#[must_use]
pub fn is_default(call: &Call, parameter: &str) -> bool {
    dageist_catalog::entry(call.entry_id())
        .is_some_and(|entry| is_default_for(call, entry, parameter))
}

fn is_default_for(call: &Call, entry: &Entry, parameter: &str) -> bool {
    let Some(found) = entry
        .parameters()
        .iter()
        .find(|candidate| candidate.name() == parameter)
    else {
        return false;
    };
    let Some(value) = call.argument(parameter) else {
        return false;
    };
    let default = found.default().value();
    match (value, found.shape()) {
        (Value::List(items), Shape::PerItem(of)) => {
            items.len() == key_count(call, entry, of)
                && items.iter().all(|item| equals(item, &default, Role::Plain))
        }
        (Value::List(items), _) => match default {
            DefaultValue::Empty => items.is_empty(),
            DefaultValue::Booleans(expected) => items
                .iter()
                .map(|item| match item {
                    Value::Boolean(value) => *value,
                    _ => None,
                })
                .eq(expected.into_iter().map(Some)),
            _ => false,
        },
        (Value::Pairs(pairs), _) => pairs.is_empty() && default == DefaultValue::Empty,
        (value, _) => equals(value, &default, found.role()),
    }
}

/// Where the items of the parameter `name` begin among the keys of `of`,
/// which are the items of `of` and then those of the starred parameter after
/// it: at the first for `of` itself, after the items of `of` for the
/// starred parameter, and nowhere for any other.
pub(super) fn key_offset(call: &Call, entry: &Entry, of: &str, name: &str) -> Option<usize> {
    if name == of {
        Some(0)
    } else if starred_after(entry, of) == Some(name) {
        Some(items_of(call, of))
    } else {
        None
    }
}

/// Whether one value is the default `default` of a parameter that plays
/// `role`.
fn equals(value: &Value, default: &DefaultValue, role: Role) -> bool {
    match (value, default) {
        (Value::Boolean(Some(value)), DefaultValue::Boolean(default)) => value == default,
        (Value::Boolean(None), DefaultValue::Unset) => true,
        (Value::Integer(value), DefaultValue::Integer(default)) => value == default,
        (Value::Integer(value), DefaultValue::Float(default)) => {
            i32::try_from(*value).is_ok_and(|integer| f64::from(integer) == *default)
        }
        (Value::Float(value), DefaultValue::Float(default)) => value == default,
        (Value::Float(value), DefaultValue::Integer(default)) => {
            i32::try_from(*default).is_ok_and(|integer| f64::from(integer) == *value)
        }
        (
            Value::String(value)
            | Value::Choice(value)
            | Value::Duration(value)
            | Value::Pattern(value)
            | Value::Path(value),
            DefaultValue::String(default),
        ) => value == default,
        (Value::Expression(expression), DefaultValue::Integer(default)) => {
            role.is_a_count()
                && matches!(alone_in(expression), Some(Value::Integer(value)) if value == default)
        }
        _ => false,
    }
}

/// The numeric or string value an expression is made of when it is only a literal: a
/// `polars.lit` with no methods and no other argument.
fn alone_in(expression: &Expression) -> Option<&Value> {
    if !expression.methods().is_empty() {
        return None;
    }
    let Root::Call(call) = expression.root() else {
        return None;
    };
    if call.entry_id() != "polars.lit" || call.arguments().len() != 1 {
        return None;
    }
    call.argument("value")
}

impl Step {
    /// The `Location` of each argument in the step that is what its parameter
    /// holds when it is not given: see [`is_default`]. They are the step's own
    /// arguments and those of the calls on its group by, and those of the calls inside the
    /// expressions it holds, in the order the step is read. `index` is where the step is in
    /// its document.
    #[must_use]
    pub fn at_default(&self, index: usize) -> Vec<Location> {
        let mut found = Vec::new();
        let base = Location::of_step(index, Some(self.id().clone()));
        in_call(self.call(), &base, &mut found);
        for (at, method) in self.methods().iter().enumerate() {
            in_call(method, &base.clone().then(Segment::Method(at)), &mut found);
        }
        found
    }
}

fn in_call(call: &Call, at: &Location, found: &mut Vec<Location>) {
    let entry = admitted_entry(call);
    for given in call.arguments() {
        let location = at
            .clone()
            .then(Segment::Parameter(given.parameter().to_owned()));
        if is_default_for(call, entry, given.parameter()) {
            found.push(location.clone());
        }
        in_value(given.value(), &location, found);
    }
}

fn in_value(value: &Value, at: &Location, found: &mut Vec<Location>) {
    match value {
        Value::Expression(expression) => {
            if let Root::Call(root) = expression.root() {
                in_call(root, &at.clone().then(Segment::Root), found);
            }
            for (index, method) in expression.methods().iter().enumerate() {
                in_call(method, &at.clone().then(Segment::Method(index)), found);
            }
        }
        Value::List(items) => {
            for (index, item) in items.iter().enumerate() {
                in_value(item, &at.clone().then(Segment::Item(index)), found);
            }
        }
        Value::Pairs(pairs) => {
            for (index, (key, entry)) in pairs.iter().enumerate() {
                in_value(key, &at.clone().then(Segment::Key(index)), found);
                in_value(entry, &at.clone().then(Segment::Value(index)), found);
            }
        }
        _ => {}
    }
}
