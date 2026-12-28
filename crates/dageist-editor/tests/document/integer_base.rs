//! The rule `integer-base-is-in-range`, which refuses a literal base of `str.to_integer` that is
//! not `2 <= base <= 36`, whatever its dtype. The grids of the adapter's harness hold the rule to
//! Polars; these are the walk's own readings of each form of literal.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::LiteralError;
use dageist_engine_contract::{
    DocumentDtype, Dtype, Inputs, LiteralValue, RefusalSource, Scalar, ScalarValue, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, document, expression_from, schema, step,
};

const RULE: &str = "integer-base-is-in-range";

/// The value the engine casts a literal to, for each dtype and value the tests give a base.
fn cast_base(value: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    let integer = match value {
        LiteralValue::Integer(integer) => *integer,
        LiteralValue::String(string) if dtype.as_dtype() == &Dtype::String => {
            let held = ScalarValue::String(string.clone());
            return Ok(Scalar::new(Dtype::String, held).expect("a string"));
        }
        LiteralValue::Null => {
            return Ok(Scalar::new(dtype.as_dtype().clone(), ScalarValue::Null).expect("a null"));
        }
        other => panic!("unexpected base in a cast: {other:?} as {dtype:?}"),
    };
    let held = match dtype.as_dtype() {
        Dtype::Int8 => match i8::try_from(integer) {
            Ok(integer) => ScalarValue::Integer(integer.into()),
            Err(_) => return Err(LiteralError::new("no Int8".to_owned())),
        },
        Dtype::Int64 => ScalarValue::Integer(integer.into()),
        Dtype::UInt128 => ScalarValue::Unsigned(u128::try_from(integer).expect("unsigned")),
        Dtype::Date => ScalarValue::Date(i32::try_from(integer).expect("a day")),
        Dtype::Time => ScalarValue::Time(integer),
        Dtype::Datetime(..) => ScalarValue::Datetime(integer),
        Dtype::Duration(_) => ScalarValue::Duration(integer),
        Dtype::Boolean => ScalarValue::Boolean(integer != 0),
        // The bits of 1, 10 and 37, and of the infinity a `Float16` rounds a large integer to.
        Dtype::Float16 => ScalarValue::Float16(match integer {
            1 => 0x3c00,
            10 => 0x4900,
            37 => 0x50a0,
            _ => 0x7c00,
        }),
        Dtype::Float32 => ScalarValue::Float32((integer as f32).to_bits()),
        Dtype::Float64 => ScalarValue::Float64((integer as f64).to_bits()),
        other => panic!("unexpected dtype of a base: {other:?}"),
    };
    Ok(Scalar::new(dtype.as_dtype().clone(), held).expect("a checked value"))
}

/// The walk of `select(s.str.to_integer(base=base))`, where `base` is a literal of `value`, cast
/// to `dtype` if one is given.
fn walked(value: Value, dtype: Option<&str>, request: &RequestContext) -> Option<Walk> {
    let engine = FixtureEngine::with_cast_literal(cast_base);
    let context = engine.context(request);
    let mut arguments = json!({ "value": value });
    if let Some(dtype) = dtype {
        arguments["dtype"] = json!({ "dtype": dtype });
    }
    let base = expression_from(call("polars.lit", arguments), vec![]);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "list": [col_then(
            "s",
            vec![call("Expr.str.to_integer", json!({ "base": base }))],
        )] } }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("s", Dtype::String)]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .ok()
}

/// Whether the walk refuses the base by the rule, and by nothing else if it refuses.
fn is_refused_by_the_rule(value: Value, dtype: Option<&str>) -> bool {
    let shown = format!("{value} as {dtype:?}");
    match refusal_of(value, dtype) {
        None => false,
        Some(RefusalSource::Rule(rule)) if rule.name() == RULE => true,
        Some(other) => panic!("{shown}: a refusal of {other:?}, not of the rule"),
    }
}

/// What the walk refuses the base by, if it refuses it.
fn refusal_of(value: Value, dtype: Option<&str>) -> Option<RefusalSource> {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let walk = walked(value, dtype, &request).expect("the scripted casts are answered");
    walk.refusal().map(|refusal| refusal.refusal().source())
}

fn integer(value: i64) -> Value {
    json!({ "integer": value })
}

#[test]
fn an_integer_base_outside_2_to_36_is_refused_whatever_its_dtype() {
    for dtype in [
        None,
        Some("Int64"),
        Some("UInt128"),
        Some("Date"),
        Some("Time"),
        Some("Datetime(time_unit='us', time_zone=None)"),
        Some("Duration(time_unit='us')"),
        Some("Float16"),
        Some("Float32"),
        Some("Float64"),
    ] {
        for (base, refused) in [(1, true), (10, false), (37, true)] {
            assert_eq!(
                is_refused_by_the_rule(integer(base), dtype),
                refused,
                "{base} as {dtype:?}"
            );
        }
    }
}

#[test]
fn each_side_of_each_bound_of_the_base_is_told_apart() {
    for (base, refused) in [(-1, true), (0, true), (1, true), (2, false), (36, false)] {
        assert_eq!(
            is_refused_by_the_rule(integer(base), None),
            refused,
            "{base}"
        );
    }
}

#[test]
fn a_boolean_a_float_and_a_string_base_are_read_as_polars_casts_them() {
    // Python Polars 2.2.0 parses in the base 36 from `lit(36.9)` and in the base 11 from
    // `lit("+11")`, and refuses `lit(True)` and a Boolean given 10 as the base 1.
    for (value, dtype, refused) in [
        (json!({ "float": 1.5 }), None, true),
        (json!({ "float": 36.9 }), None, false),
        (json!({ "float": 37.0 }), None, true),
        (json!({ "float": -0.5 }), None, true),
        (json!({ "string": "36" }), None, false),
        (json!({ "string": "+11" }), None, false),
        (json!({ "string": "37" }), None, true),
        (json!({ "string": "37" }), Some("String"), true),
        (json!({ "string": "36" }), Some("String"), false),
        (json!({ "boolean": true }), None, true),
        (integer(10), Some("Boolean"), true),
    ] {
        assert_eq!(
            is_refused_by_the_rule(value.clone(), dtype),
            refused,
            "{value} as {dtype:?}"
        );
    }
}

#[test]
fn a_base_the_walk_reads_no_integer_of_is_not_refused_by_the_rule() {
    // The tables refuse a `None` without a dtype as the base, as they did before the rule.
    for (value, dtype) in [
        (json!({ "string": "x" }), None),
        (json!({ "float": 1e30 }), None),
        (json!({ "boolean": null }), None),
        (json!({ "boolean": null }), Some("Int64")),
        // A `Float16` rounds it to infinity, which holds no integer.
        (integer(4_294_967_295), Some("Float16")),
    ] {
        let refused = refusal_of(value.clone(), dtype);
        assert!(
            !matches!(&refused, Some(RefusalSource::Rule(rule)) if rule.name() == RULE),
            "{value} as {dtype:?}: {refused:?}"
        );
    }
}

#[test]
fn an_integer_that_does_not_cast_to_its_dtype_is_refused_by_the_integer_written() {
    assert!(is_refused_by_the_rule(integer(300), Some("Int8")));
}

#[test]
fn a_cast_that_the_engine_does_not_answer_ends_the_walk() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    request.cancel();
    assert!(walked(integer(1), Some("Date"), &request).is_none());
}
