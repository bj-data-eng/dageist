//! Builders of conditions: `when`, `then` and `otherwise`.

use super::super::{Arguments, BuildError, Conditional, backend_error};
use super::reading::{predicates_and_constraints, refused};
use dageist_catalog::call::ConditionStage;
use polars::prelude::{Expr, all_horizontal, when};

/// The one condition `*predicates` and `**constraints` make, which holds where
/// every one of them does, as Python's `when` takes them.
pub(super) fn condition(arguments: &Arguments) -> Result<Expr, BuildError> {
    let mut predicates = predicates_and_constraints(arguments)?;
    match predicates.len() {
        0 => Err(refused(
            "at least one predicate or constraint must be provided",
        )),
        1 => Ok(predicates.remove(0)),
        _ => Ok(all_horizontal(&predicates).map_err(backend_error)?),
    }
}

pub(super) fn polars_when(arguments: &Arguments) -> Result<Conditional, BuildError> {
    Ok(Conditional::When(when(condition(arguments)?)))
}

pub(super) fn when_then(
    after: Conditional,
    arguments: &Arguments,
) -> Result<Conditional, BuildError> {
    match after {
        Conditional::When(when) => Ok(Conditional::Then(
            when.then(arguments.required_expression("statement")?),
        )),
        other => Err(other.out_of_order(ConditionStage::When.name())),
    }
}

pub(super) fn then_when(
    after: Conditional,
    arguments: &Arguments,
) -> Result<Conditional, BuildError> {
    match after {
        Conditional::Then(then) => Ok(Conditional::ChainedWhen(then.when(condition(arguments)?))),
        other => Err(other.out_of_order(ConditionStage::Then.name())),
    }
}

pub(super) fn then_otherwise(
    after: Conditional,
    arguments: &Arguments,
) -> Result<Expr, BuildError> {
    match after {
        Conditional::Then(then) => Ok(then.otherwise(arguments.required_expression("statement")?)),
        other => Err(other.out_of_order(ConditionStage::Then.name())),
    }
}

pub(super) fn chained_when_then(
    after: Conditional,
    arguments: &Arguments,
) -> Result<Conditional, BuildError> {
    match after {
        Conditional::ChainedWhen(when) => Ok(Conditional::ChainedThen(
            when.then(arguments.required_expression("statement")?),
        )),
        other => Err(other.out_of_order(ConditionStage::ChainedWhen.name())),
    }
}

pub(super) fn chained_then_when(
    after: Conditional,
    arguments: &Arguments,
) -> Result<Conditional, BuildError> {
    match after {
        Conditional::ChainedThen(then) => {
            Ok(Conditional::ChainedWhen(then.when(condition(arguments)?)))
        }
        other => Err(other.out_of_order(ConditionStage::ChainedThen.name())),
    }
}

pub(super) fn chained_then_otherwise(
    after: Conditional,
    arguments: &Arguments,
) -> Result<Expr, BuildError> {
    match after {
        Conditional::ChainedThen(then) => {
            Ok(then.otherwise(arguments.required_expression("statement")?))
        }
        other => Err(other.out_of_order(ConditionStage::ChainedThen.name())),
    }
}
