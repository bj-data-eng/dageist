//! The initial settings of the new parts of a document: a step, a method of an
//! expression, an option, a test of a condition.
//!
//! The catalogue says what each is added with, as [`Setting`]s: Polars'
//! defaults and the editor's first choices of a value. This turns them into
//! the values a document holds. Where a setting is still to be given, an
//! expression has a hole, which the report says is incomplete; any other type
//! of argument has no value that stands for a missing one, so it is left out, and the
//! report says it must be given.

use crate::allowed::{self, InsertionPoint};
use crate::catalog::{self, Setting, StepEntry, StepFrame};
use dageist_catalog::{Entry, Kind, KindName, Parameter, ParameterDefault, Shape};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{BuildError, DocumentDtype, TimeZonePolicy};

use super::super::error::{Cause, DocumentRefusal, Segment};
use super::super::model::{
    admitted_entry, checked_call, checked_expression, column_expression, function,
    literal_expression, value_from_literal,
};
use super::error::EditProblem;
use super::path::{Fault, with_named_argument};
use dageist_engine_contract::{Call, Expression, Root, Value};

/// What `kind` takes of an expression, for a setting that stands for one.
const ANY_EXPRESSION: Kind = Kind::Expression(&[]);

/// The value a setting is for the parameter `parameter` of `Kind` `kind`, or
/// `None` where it stands for no value a document holds.
fn value_of(
    setting: &Setting,
    parameter: &'static str,
    kind: Kind,
) -> Result<Option<Value>, DocumentRefusal> {
    let expression = matches!(kind, Kind::Expression(_));
    Ok(Some(match setting {
        Setting::ToGive => {
            return Ok(expression.then(|| Value::Expression(Expression::hole())));
        }
        Setting::Boolean(boolean) => Value::Boolean(Some(*boolean)),
        Setting::Integer(value) if expression => {
            Value::Expression(literal_expression(&allowed::Literal::Integer(*value))?)
        }
        Setting::Integer(value) => value_from_literal(&allowed::Literal::Integer(*value), kind),
        Setting::Float(value) if expression => {
            Value::Expression(literal_expression(&allowed::Literal::Float(*value))?)
        }
        Setting::Float(value) => value_from_literal(&allowed::Literal::Float(*value), kind),
        Setting::String(string) if expression => Value::Expression(literal_expression(
            &allowed::Literal::String(string.clone()),
        )?),
        Setting::String(string) if kind == Kind::Column => Value::Columns(vec![string.clone()]),
        Setting::String(string) if kind == Kind::Field => Value::Field(string.clone()),
        Setting::String(string) => {
            value_from_literal(&allowed::Literal::String(string.clone()), kind)
        }
        Setting::Word(word) => match kind {
            Kind::Column => Value::Columns(vec![word.clone()]),
            Kind::Field => Value::Field(word.clone()),
            Kind::Table => Value::Table(word.clone()),
            Kind::Choice(_) => Value::Choice(word.clone()),
            Kind::TimeZone => Value::TimeZone(None),
            Kind::Dtype => Value::Dtype(
                DocumentDtype::parse(word, TimeZonePolicy::Bypass)
                    .map_err(|_| wrong_kind(parameter, KindName::Dtype.name()))?,
            ),
            _ => Value::String(word.clone()),
        },
        Setting::Column(name) => Value::Expression(column_expression(name)?),
        Setting::Element(method) => {
            let element = checked_call(function("polars.element")?, [])?;
            let method = checked_call(function(&format!("Expr.{method}"))?, [])?;
            Value::Expression(checked_expression(Root::Call(element), vec![method])?)
        }
        Setting::Comparison {
            entry,
            column,
            other,
        } => {
            let Some(Value::Expression(field)) = value_of(column, parameter, ANY_EXPRESSION)?
            else {
                return Err(wrong_kind(parameter, KindName::Expression.name()));
            };
            let other = value_of(other, parameter, ANY_EXPRESSION)?
                .ok_or_else(|| wrong_kind(parameter, KindName::Expression.name()))?;
            let method = checked_call(function(entry)?, [("other", other)])?;
            let mut methods = field.methods().to_vec();
            methods.push(method);
            Value::Expression(checked_expression(field.root().clone(), methods)?)
        }
        Setting::List(items) => Value::List(
            items
                .iter()
                .map(|item| value_of(item, parameter, kind))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .flatten()
                .collect(),
        ),
        Setting::Pairs(pairs) => {
            let (key_kind, value_kind) = match kind {
                Kind::Pairs(key_kind, value_kind) => (key_kind, value_kind),
                Kind::ColumnDtypes => (&Kind::Column, &Kind::Dtype),
                _ => return Err(wrong_kind(parameter, KindName::Dict.name())),
            };
            let mut entries = Vec::with_capacity(pairs.len());
            for (key, value) in pairs {
                let key = value_of(key, parameter, *key_kind)?;
                let value = value_of(value, parameter, *value_kind)?;
                if let (Some(key), Some(value)) = (key, value) {
                    entries.push((key, value));
                }
            }
            Value::Pairs(entries)
        }
    }))
}

fn wrong_kind(parameter: &'static str, expected: &'static str) -> DocumentRefusal {
    DocumentRefusal::new(Cause::Arguments(BuildError::WrongKind {
        parameter: parameter.into(),
        expected: expected.into(),
        found: "an argument of another kind".into(),
    }))
}

/// The argument a setting is for `parameter`, in the shape the parameter holds
/// it, or `None` where it stands for no value a document holds.
fn parameter_value(
    setting: &Setting,
    parameter: &'static Parameter,
) -> Result<Option<Value>, DocumentRefusal> {
    let value = value_of(setting, parameter.name(), parameter.kind())?;
    Ok(match (parameter.shape(), setting, value) {
        // A parameter that holds a list is added with a list of one still to be given.
        (Shape::Many, Setting::ToGive, Some(value)) => Some(Value::List(vec![value])),
        // Anything else that is not a list is the one item of one.
        (Shape::Many, Setting::List(_), value) => value,
        (Shape::Many, _, Some(value)) => Some(Value::List(vec![value])),
        (_, _, value) => value,
    })
}

/// The call a new step of `entry` is added as, on `frame`.
pub(super) fn step_call(entry: &'static Entry, frame: &StepFrame<'_>) -> Result<Call, Fault> {
    let step_entry = started(entry, frame)?;
    call_of(entry, step_entry.arguments())
}

/// The calls a new step of `entry` is added with after its call, on `frame`: no call, except for
/// a step that groups, which is added with the call that finishes the grouping.
pub(super) fn step_methods(
    entry: &'static Entry,
    frame: &StepFrame<'_>,
) -> Result<Vec<Call>, Fault> {
    started(entry, frame)?
        .methods()
        .iter()
        .map(|method| {
            let entry = function(method.entry()).map_err(Fault::refused)?;
            call_of(entry, method.arguments())
        })
        .collect()
}

/// The call a new call of a group by, `entry`, is added as, or the call `from` becomes when it is
/// swapped for `entry`: what `from` had is kept for the parameters `entry` has of the same name,
/// `Kind` and shape, and every other parameter is set as the catalogue says.
pub(super) fn group_call(entry: &'static Entry, from: Option<&Call>) -> Result<Call, Fault> {
    let method_start = catalog::start_method(entry).ok_or_else(|| {
        Fault::here(EditProblem::NotAStep {
            entry: entry.id().as_str(),
        })
    })?;
    let mut call = call_of(entry, method_start.arguments())?;
    if let Some(old) = from {
        let old_entry = admitted_entry(old);
        for held in old.arguments() {
            let same = |parameter: &Parameter| {
                old_entry
                    .parameters()
                    .iter()
                    .find(|old| old.name() == parameter.name())
                    .is_some_and(|old| {
                        old.kind() == parameter.kind() && old.shape() == parameter.shape()
                    })
            };
            if entry
                .parameters()
                .iter()
                .any(|parameter| parameter.name() == held.parameter() && same(parameter))
            {
                call = with_named_argument(&call, held.parameter(), Some(held.value().clone()))?;
            }
        }
    }
    Ok(call)
}

fn started(entry: &'static Entry, frame: &StepFrame<'_>) -> Result<StepEntry, Fault> {
    catalog::step_entry(entry, frame).ok_or_else(|| {
        Fault::here(EditProblem::NotAStep {
            entry: entry.id().as_str(),
        })
    })
}

/// The call of `entry` with the initial `settings`.
fn call_of(entry: &'static Entry, settings: &[(&'static str, Setting)]) -> Result<Call, Fault> {
    let mut given = Vec::new();
    for (name, setting) in settings {
        let Some(parameter) = entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == *name)
        else {
            continue;
        };
        if let Some(value) = parameter_value(setting, parameter).map_err(Fault::refused)? {
            given.push((*name, value));
        }
    }
    checked_call(entry, given).map_err(Fault::refused)
}

/// A new test of a condition: a comparison of a column and a value, each still
/// to be given.
pub(super) fn started_predicate() -> Result<Value, Fault> {
    value_of(&Setting::started_predicate(), "predicates", ANY_EXPRESSION)
        .map_err(Fault::refused)?
        .ok_or_else(|| Fault::refused(wrong_kind("predicates", KindName::Expression.name())))
}

/// What an argument that is an expression still to be picked is for
/// `parameter`.
fn unfilled(parameter: &Parameter) -> Value {
    let hole = Value::Expression(Expression::hole());
    if parameter.shape() == Shape::Many {
        Value::List(vec![hole])
    } else {
        hole
    }
}

/// Whether `value` holds only what is still to be picked.
fn is_unpicked(value: &Value) -> bool {
    match value {
        Value::Expression(expression) => {
            matches!(expression.root(), Root::Hole) && expression.methods().is_empty()
        }
        Value::List(items) => items.iter().all(is_unpicked),
        _ => false,
    }
}

/// `value` as a parameter of `shape` holds it: a list for a parameter that
/// holds one, and the first of a list for a parameter that holds one.
fn in_shape(value: Value, shape: Shape) -> Value {
    match (shape, value) {
        (Shape::Many, list @ Value::List(_)) => list,
        (Shape::Many, one) => Value::List(vec![one]),
        (_, Value::List(items)) => items
            .into_iter()
            .next()
            .unwrap_or_else(|| Value::Expression(Expression::hole())),
        (_, one) => one,
    }
}

/// The first parameter of `entry`, when it takes an expression: the argument
/// of a method, which is drawn where the method is.
fn argument_parameter(entry: &Entry) -> Option<&'static Parameter> {
    entry
        .parameters()
        .first()
        .filter(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
}

/// The call of the method `entry` as a method added where `insertion_point` says it
/// stands, or as the method `from` becomes when it is swapped for `entry`.
///
/// The first parameter, when it takes an expression, is given: what `from`
/// had for its own, when that was picked; otherwise the default the tables
/// allow there, a numeric or string literal; otherwise no argument, where Polars is
/// left to its default; otherwise a hole. The options `from` had are kept for
/// the parameters `entry` has of the same name, `Kind` and shape. A parameter
/// the method must be given and that is no argument is added as a hole for an
/// expression and is left out otherwise.
pub(super) fn method_call(
    entry: &'static Entry,
    insertion_point: Option<&InsertionPoint>,
    from: Option<&Call>,
    questions: QuestionContext<'_>,
) -> Result<Call, Fault> {
    let mut given: Vec<(&'static str, Value)> = Vec::new();
    if let Some(first) = argument_parameter(entry) {
        let carried = from
            .and_then(|old| {
                argument_parameter(admitted_entry(old))
                    .and_then(|parameter| old.argument(parameter.name()))
            })
            .filter(|value| !is_unpicked(value))
            .map(|value| in_shape(value.clone(), first.shape()));
        if let Some(value) = carried {
            given.push((first.name(), value));
        } else {
            let default = insertion_point
                .map(|insertion_point| allowed::default_argument(entry, insertion_point, questions))
                .transpose()
                .map_err(|error| Fault::here(EditProblem::Engine(error)))?
                .flatten();
            if let Some(default) = default {
                let value = Value::Expression(
                    literal_expression(default.literal()).map_err(Fault::refused)?,
                );
                given.push((default.parameter(), in_shape(value, first.shape())));
            } else if allowed::left_out_at_start(entry) != Some(first.name()) {
                given.push((first.name(), unfilled(first)));
            }
        }
    }
    if let Some(old) = from {
        let old_entry = admitted_entry(old);
        let old_argument = argument_parameter(old_entry).map(Parameter::name);
        for held in old.arguments() {
            if Some(held.parameter()) == old_argument {
                continue;
            }
            let same = |parameter: &Parameter| {
                old_entry
                    .parameters()
                    .iter()
                    .find(|old| old.name() == parameter.name())
                    .is_some_and(|old| {
                        old.kind() == parameter.kind() && old.shape() == parameter.shape()
                    })
            };
            if let Some(parameter) = entry
                .parameters()
                .iter()
                .find(|parameter| parameter.name() == held.parameter() && same(parameter))
                && !given.iter().any(|(name, _)| *name == parameter.name())
            {
                given.push((parameter.name(), held.value().clone()));
            }
        }
    }
    for name in allowed::unset_parameters_at_root(entry) {
        if given.iter().any(|(held, _)| *held == name) {
            continue;
        }
        let Some(parameter) = entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == name)
        else {
            continue;
        };
        if let Some(value) = parameter_value(&catalog::start_setting(parameter), parameter)
            .map_err(Fault::refused)?
        {
            given.push((name, value));
        }
    }
    given.sort_by_key(|(name, _)| {
        entry
            .parameters()
            .iter()
            .position(|parameter| parameter.name() == *name)
    });
    checked_call(entry, given).map_err(Fault::refused)
}

/// The call of the function `entry` as the root of an expression, and the
/// methods that complete what it begins: no method, except for `polars.when`,
/// which is a condition and is added with a test, and is completed by a `then` and an
/// `otherwise` that are still to be picked.
pub(super) fn root_calls(entry: &'static Entry) -> Result<(Call, Vec<Call>), Fault> {
    let mut given: Vec<(&'static str, Value)> = Vec::new();
    for parameter in entry.parameters() {
        if parameter.default() == ParameterDefault::Required
            && matches!(parameter.kind(), Kind::Expression(_))
        {
            given.push((parameter.name(), unfilled(parameter)));
        }
    }
    let mut methods = Vec::new();
    if entry.id().as_str() == "polars.when" {
        given.retain(|(name, _)| *name != "predicates");
        given.push(("predicates", Value::List(vec![started_predicate()?])));
        for id in ["When.then", "Then.otherwise"] {
            let statement = Value::Expression(Expression::hole());
            methods.push(
                checked_call(
                    function(id).map_err(Fault::refused)?,
                    [("statement", statement)],
                )
                .map_err(Fault::refused)?,
            );
        }
    }
    let root = checked_call(entry, given).map_err(Fault::refused)?;
    Ok((root, methods))
}

/// The call of the function `entry` as the root of an expression that holds `expression` as its
/// first value, and the methods that complete what it begins, as [`root_calls`] gives them.
/// `expression` is the one item of the list the first parameter that takes an expression holds, or
/// its one value; the other parameters the function must be given are added as holes. `None` where
/// the function has no such parameter.
pub(super) fn wrapping_calls(
    entry: &'static Entry,
    expression: Expression,
) -> Result<Option<(Call, Vec<Call>)>, Fault> {
    let Some(first) = allowed::wrapped_parameter(entry) else {
        return Ok(None);
    };
    let (root, methods) = root_calls(entry)?;
    let held = in_shape(Value::Expression(expression), first.shape());
    Ok(Some((
        with_named_argument(&root, first.name(), Some(held))?,
        methods,
    )))
}

/// What the option `parameter` of `call` is set to when it is added.
pub(super) fn option_start(call: &Call, parameter: &'static Parameter) -> Result<Value, Fault> {
    if matches!(parameter.kind(), Kind::Boolean | Kind::Choice(_)) {
        // Which word it may be set to depends on the options already set.
        let chosen: Vec<(&str, String)> = call
            .arguments()
            .iter()
            .filter_map(|held| match held.value() {
                Value::Boolean(Some(boolean)) => Some((held.parameter(), boolean.to_string())),
                Value::Choice(word) => Some((held.parameter(), word.clone())),
                _ => None,
            })
            .collect();
        let chosen: Vec<(&str, &str)> = chosen
            .iter()
            .map(|(name, word)| (*name, word.as_str()))
            .collect();
        let offers = allowed::option_offers(admitted_entry(call), &chosen);
        if let Some(offer) = offers
            .iter()
            .find(|offer| offer.parameter() == parameter.name())
        {
            return match (offer.starter(), offer.stuck()) {
                (Some(word), _) if parameter.kind() == Kind::Boolean => {
                    Ok(Value::Boolean(Some(word == "true")))
                }
                (Some(word), _) => Ok(Value::Choice(word.to_owned())),
                (None, Some(refusal)) => {
                    Err(at_parameter(parameter, EditProblem::CannotAdd(refusal)))
                }
                (None, None) => Err(needs_value(parameter)),
            };
        }
    }
    parameter_value(&catalog::start_setting(parameter), parameter)
        .map_err(Fault::refused)?
        .ok_or_else(|| needs_value(parameter))
}

fn needs_value(parameter: &Parameter) -> Fault {
    at_parameter(
        parameter,
        EditProblem::NeedsValue {
            parameter: parameter.name(),
        },
    )
}

/// A fault at the argument of `parameter` of the call the edit has come to.
fn at_parameter(parameter: &Parameter, problem: EditProblem) -> Fault {
    Fault::inside(
        vec![Segment::Parameter(parameter.name().to_owned())],
        problem,
    )
}

/// What a parameter holds when it is not given, as an argument, for the items
/// of a parameter that holds one for each item of another. `None` where the
/// default is not a value a document holds.
pub(super) fn default_value(parameter: &Parameter) -> Option<Value> {
    use dageist_catalog::DefaultValue;
    Some(match (parameter.kind(), parameter.default().value()) {
        (Kind::Boolean, DefaultValue::Boolean(boolean)) => Value::Boolean(Some(boolean)),
        (Kind::Boolean, DefaultValue::Unset) => Value::Boolean(None),
        (Kind::Choice(_), DefaultValue::String(word)) => Value::Choice(word),
        (Kind::Value(_), DefaultValue::Integer(value)) => Value::Integer(value),
        (Kind::Value(_), DefaultValue::Float(value)) => Value::Float(value),
        _ => return None,
    })
}
