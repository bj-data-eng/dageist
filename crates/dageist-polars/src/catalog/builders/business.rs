//! Builders of the business-day calls: the days a week counts, the holidays that do not count, and
//! what a start date that is no business day rolls to.

use super::super::{Argument, Arguments, BuildError, backend_error};
use dageist_catalog::KindName;
use dageist_catalog::choices::BUSINESS_ROLL;
use polars::prelude::{AnyValue, DataType, Expr, PolarsError, Roll, Scalar, Series, lit};

/// The week mask a call is given, as Python reads it: seven Booleans, Monday first, or the working
/// week where none is given. A sequence of another length is refused with Python's words, and a
/// value that is not a Boolean as the constructor of a `bool` refuses it.
fn week_mask(arguments: &Arguments) -> Result<[bool; 7], BuildError> {
    let Some(given) = arguments.get("week_mask") else {
        return Ok([true, true, true, true, true, false, false]);
    };
    let Argument::Many(items) = given else {
        return Err(Arguments::wrong(
            "week_mask",
            KindName::ListOfBooleans.name(),
            given,
        ));
    };
    if items.len() != 7 {
        return Err(backend_error(PolarsError::InvalidOperation(
            format!("expected a sequence of length 7 (got {})", items.len()).into(),
        )));
    }
    let mut week = [false; 7];
    for (day, item) in week.iter_mut().zip(items) {
        match item {
            Argument::Boolean(Some(on)) => *day = *on,
            Argument::Boolean(None) => {
                return Err(backend_error(PolarsError::InvalidOperation(
                    "'None' is not an instance of 'bool'".into(),
                )));
            }
            other => {
                return Err(Arguments::wrong(
                    "week_mask",
                    KindName::Boolean.name(),
                    other,
                ));
            }
        }
    }
    Ok(week)
}

/// The holidays a call is given: the expression, or, where none is given, one empty list of `Date`,
/// which Python makes of an empty collection.
fn holidays(arguments: &Arguments) -> Result<Expr, BuildError> {
    if let Some(held) = arguments.expression("holidays")? {
        return Ok(held);
    }
    let none = Series::new_empty("".into(), &DataType::Date);
    Ok(lit(Scalar::new(
        DataType::List(Box::new(DataType::Date)),
        AnyValue::List(none),
    )))
}

pub(super) fn dt_add_business_days(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let roll = match arguments.choice("roll", BUSINESS_ROLL, "raise")? {
        "forward" => Roll::Forward,
        "backward" => Roll::Backward,
        _ => Roll::Raise,
    };
    Ok(expr.dt().add_business_days(
        arguments.required_expression("n")?,
        week_mask(arguments)?,
        holidays(arguments)?,
        roll,
    ))
}

pub(super) fn dt_is_business_day(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .is_business_day(week_mask(arguments)?, holidays(arguments)?))
}

pub(super) fn polars_business_day_count(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(polars::lazy::dsl::business_day_count(
        arguments.required_expression("start")?,
        arguments.required_expression("end")?,
        week_mask(arguments)?,
        holidays(arguments)?,
    ))
}
