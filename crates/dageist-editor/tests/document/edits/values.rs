//! The arguments an edit makes from what was entered: a literal given to a parameter of a `Kind`.

use dageist_catalog::{Kind, ValueType};
use dageist_editor::allowed::Literal;
use dageist_editor::document::{Cause, EditProblem, value_from_literal};
use dageist_engine_contract::{BuildError, Segment, Value};
use serde_json::json;

use super::{inside, parameter, read, refused};
use crate::support::{call, expression_from, field_then, many, step};

fn string_literal(word: &str) -> Literal {
    Literal::String(word.to_owned())
}

#[test]
fn a_string_is_the_type_of_argument_its_parameter_takes() {
    let word = || string_literal("1mo");
    assert_eq!(
        value_from_literal(&word(), Kind::Duration),
        Value::Duration("1mo".to_owned())
    );
    assert_eq!(
        value_from_literal(&string_literal("[aeiou]"), Kind::Pattern),
        Value::Pattern("[aeiou]".to_owned())
    );
    assert_eq!(
        value_from_literal(&string_literal("Europe/Berlin"), Kind::TimeZone),
        Value::TimeZone(Some("Europe/Berlin".to_owned()))
    );
    assert_eq!(
        value_from_literal(&string_literal("data/documents.parquet"), Kind::Path),
        Value::Path("data/documents.parquet".to_owned())
    );
    assert_eq!(
        value_from_literal(&word(), Kind::Value(ValueType::String)),
        Value::String("1mo".to_owned())
    );
}

#[test]
fn a_number_is_the_type_of_number_its_parameter_takes() {
    assert_eq!(
        value_from_literal(&Literal::Integer(3), Kind::Value(ValueType::Integer)),
        Value::Integer(3)
    );
    // An integer given to a parameter of numbers is the number it names.
    assert_eq!(
        value_from_literal(&Literal::Integer(3), Kind::Value(ValueType::Float)),
        Value::Float(3.0)
    );
    assert_eq!(
        value_from_literal(&Literal::Float(2.5), Kind::Value(ValueType::Float)),
        Value::Float(2.5)
    );
    assert_eq!(
        value_from_literal(&Literal::Integer(3), Kind::Value(ValueType::Any)),
        Value::Integer(3)
    );
}

#[test]
fn the_largest_integer_a_float_holds_exactly_is_still_a_number() {
    // 2^53 is the last integer below which every integer is exact.
    let exact = 1_i64 << 53;
    assert_eq!(
        value_from_literal(&Literal::Integer(exact), Kind::Value(ValueType::Float)),
        Value::Float(9_007_199_254_740_992.0)
    );
}

#[test]
fn an_integer_a_float_cannot_hold_exactly_stays_an_integer_for_the_model_to_refuse() {
    // 2^53 + 1 is the first integer that has no float of its own.
    let inexact = (1_i64 << 53) + 1;
    assert_eq!(
        value_from_literal(&Literal::Integer(inexact), Kind::Value(ValueType::Float)),
        Value::Integer(inexact)
    );
    assert_eq!(
        value_from_literal(&Literal::Integer(i64::MAX), Kind::Value(ValueType::Float)),
        Value::Integer(i64::MAX)
    );
    // Put into a parameter of numbers, it is refused where it was put and no value is rounded.
    let document = read(vec![step(
        "close",
        "LazyFrame.select",
        json!({ "exprs": many(vec![field_then("a", vec![call("Expr.is_close", json!({ "other": expression_from(json!({ "hole": null }), vec![]) }))])]) }),
    )]);
    let abs_tol = inside(
        0,
        "close",
        vec![
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(0),
            parameter("abs_tol"),
        ],
    );
    let error = refused(document.set_argument(
        &abs_tol,
        value_from_literal(&Literal::Integer(inexact), Kind::Value(ValueType::Float)),
    ));
    assert!(matches!(
        error.problem(),
        EditProblem::Refused(Cause::Arguments(BuildError::WrongKind {
            parameter,
            ..
        })) if parameter.as_ref() == "abs_tol"
    ));
    assert_eq!(error.location(), &abs_tol);
}
