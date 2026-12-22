//! What the walk says of the statistics of two expressions, the angle of two, and the methods that
//! make a column of another length: `append`, `extend_constant` and `arg_true`. The columns are
//! the ones each test names, and the engine is the in-process one.

use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, InsertionPoint};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::LiteralError;
use dageist_engine_contract::{
    DocumentDtype, Dtype, Field, Inputs, LiteralValue, RefusalSource, Rule, Scalar, ScalarValue,
    Schema, Segment, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, column_argument, document, expression_from,
    integer_literal, many, schema, step, string_literal,
};

fn columns() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("k", Dtype::Int64),
        ("g", Dtype::Float64),
        ("s", Dtype::String),
        ("f", Dtype::Boolean),
        ("m1", Dtype::Decimal(10, 2)),
        ("m3", Dtype::Decimal(38, 10)),
        ("t_us", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("t_ns", Dtype::Datetime(TimeUnit::Nanoseconds, None)),
        (
            "z_utc",
            Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
        ),
        (
            "z_berlin",
            Dtype::Datetime(TimeUnit::Microseconds, Some("Europe/Berlin".to_owned())),
        ),
        ("o", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
    ])
}

/// What the engine says of a numeric literal as a dtype of integers or of floats: the value
/// as the dtype holds it, or a null.
fn cast_literal(value: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    let held = match (value, dtype.as_dtype()) {
        (LiteralValue::Null, _) => ScalarValue::Null,
        (LiteralValue::Integer(integer), Dtype::Int8 | Dtype::Int64) => {
            ScalarValue::Integer(i128::from(*integer))
        }
        (LiteralValue::Integer(integer), Dtype::UInt8) => ScalarValue::Unsigned(
            u128::try_from(*integer).expect("a count of values that no unsigned integer refuses"),
        ),
        // The bits of the half-precision floats 3.0 and -128.0.
        (LiteralValue::Integer(3), Dtype::Float16) => ScalarValue::Float16(0x4200),
        (LiteralValue::Integer(-128), Dtype::Float16) => ScalarValue::Float16(0xd800),
        (LiteralValue::Float(float), Dtype::Float32) => {
            ScalarValue::Float32((float.get() as f32).to_bits())
        }
        (LiteralValue::Float(float), Dtype::Float64) => ScalarValue::Float64(float.to_bits()),
        other => panic!("unexpected cast literal: {other:?}"),
    };
    Ok(Scalar::new(dtype.as_dtype().clone(), held).expect("a checked value"))
}

/// The walk of `select(items)` over the columns.
fn selecting(items: Vec<Value>) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_cast_literal(cast_literal);
    let context = engine.context(&request);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &columns(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

/// What the first item of a select gives, and the name of the rule that refuses it.
fn walked(item: Value) -> (Option<InsertionPoint>, Option<&'static str>) {
    let walk = selecting(vec![item]);
    let gave = walk
        .expressions()
        .iter()
        .find(|expression| {
            expression.location().path()
                == [Segment::Parameter("exprs".to_owned()), Segment::Item(0)]
        })
        .and_then(|expression| expression.insertion_points().last().copied().flatten());
    (gave, refused_by(&walk))
}

fn refused_by(walk: &Walk) -> Option<&'static str> {
    walk.refusal()
        .map(|walked| match walked.refusal().source() {
            RefusalSource::Rule(rule) => rule.name(),
            RefusalSource::Polars(_) => "polars",
            other => panic!("{other:?}: {:?}", walked.refusal()),
        })
}

fn gives(dtype: Representative, result_length: ResultLength) -> Option<InsertionPoint> {
    Some(InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype,
            result_length,
        },
    ))
}

/// The function `entry` given the arguments `named`, each of them the column its name says.
fn function_root(entry: &str, named: &[(&str, &str)], more: Value) -> Value {
    let mut arguments = more;
    for (parameter, column) in named {
        arguments[*parameter] = column_argument(column);
    }
    expression_from(call(entry, arguments), vec![])
}

/// The column `name` followed by the one method `entry` given `arguments`.
fn method(name: &str, entry: &str, arguments: Value) -> Value {
    crate::support::col_then(name, vec![call(entry, arguments)])
}

fn float_literal(value: f64) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "float": value } })),
        vec![],
    )
}

fn literal_with_dtype(value: Value, dtype: &str) -> Value {
    expression_from(
        call(
            "polars.lit",
            json!({ "value": value, "dtype": { "dtype": dtype } }),
        ),
        vec![],
    )
}

#[test]
fn a_correlation_and_a_covariance_of_two_columns_are_one_float() {
    for entry in ["polars.corr", "polars.cov"] {
        let (gave, refused) = walked(function_root(entry, &[("a", "a"), ("b", "k")], json!({})));
        assert_eq!(refused, None, "{entry}");
        assert_eq!(
            gave,
            gives(Representative::Float64, ResultLength::Scalar),
            "{entry}"
        );
    }
}

#[test]
fn a_correlation_refuses_a_string_and_two_booleans_but_takes_a_boolean_beside_a_numeric_column() {
    // Polars' streaming engine does not take a Boolean or a string of the pair, where a Boolean
    // beside a numeric value is cast to its dtype, as the tables measure.
    for entry in ["polars.corr", "polars.cov"] {
        for (first, second, taken) in [
            ("a", "f", true),
            ("f", "a", true),
            ("a", "s", false),
            ("s", "a", false),
            ("f", "f", false),
        ] {
            let (_, refused) = walked(function_root(
                entry,
                &[("a", first), ("b", second)],
                json!({}),
            ));
            assert_eq!(refused.is_none(), taken, "{entry} of {first} and {second}");
        }
    }
}

#[test]
fn a_rolling_statistic_of_two_columns_is_a_float_for_each_row() {
    for entry in ["polars.rolling_corr", "polars.rolling_cov"] {
        let (gave, refused) = walked(function_root(
            entry,
            &[("a", "a"), ("b", "k")],
            json!({ "window_size": { "integer": 3 } }),
        ));
        assert_eq!(refused, None, "{entry}");
        assert_eq!(
            gave,
            gives(Representative::Float64, ResultLength::FrameLength),
            "{entry}"
        );
    }
}

#[test]
fn the_angle_of_two_numeric_columns_is_a_float_for_each_row() {
    for (y, x) in [("a", "k"), ("g", "a"), ("a", "g")] {
        let (gave, refused) = walked(function_root(
            "polars.arctan2",
            &[("y", y), ("x", x)],
            json!({}),
        ));
        assert_eq!(refused, None, "{y} over {x}");
        assert_eq!(
            gave,
            gives(Representative::Float64, ResultLength::FrameLength)
        );
    }
}

#[test]
fn the_angle_of_a_struct_is_refused_as_the_height_and_as_the_distance() {
    for (y, x) in [("o", "a"), ("a", "o"), ("o", "o")] {
        let (_, refused) = walked(function_root(
            "polars.arctan2",
            &[("y", y), ("x", x)],
            json!({}),
        ));
        assert_eq!(
            refused,
            Some(Rule::AngleIsNotOfAStruct.name()),
            "{y} over {x}"
        );
    }
}

/// The field `x` of the struct column `o`.
fn the_field() -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": ["o"] } })),
        vec![call(
            "Expr.struct.field",
            json!({ "name": { "field": "x" } }),
        )],
    )
}

#[test]
fn each_function_of_two_expressions_is_named_after_the_first_of_them() {
    // Python Polars 2.2.0 names the call after its first expression, which an item that reads a
    // field of that name beside it repeats; a field written second does not name it.
    let two = |entry: &str, first: &str, second: &str, more: Value| {
        let mut arguments = more;
        arguments[first] = the_field();
        arguments[second] = column_argument("a");
        expression_from(call(entry, arguments), vec![])
    };
    let window = json!({ "window_size": { "integer": 2 } });
    let named_x = [
        two("polars.corr", "a", "b", json!({})),
        two("polars.cov", "a", "b", json!({})),
        two("polars.rolling_corr", "a", "b", window.clone()),
        two("polars.rolling_cov", "a", "b", window.clone()),
        two("polars.arctan2", "y", "x", json!({})),
    ];
    let named_a = [
        two("polars.corr", "b", "a", json!({})),
        two("polars.cov", "b", "a", json!({})),
        two("polars.rolling_corr", "b", "a", window.clone()),
        two("polars.rolling_cov", "b", "a", window),
        two("polars.arctan2", "x", "y", json!({})),
    ];
    for (at, (first, second)) in named_x.into_iter().zip(named_a).enumerate() {
        let beside_the_first = selecting(vec![first, the_field()]);
        assert_eq!(
            refused_by(&beside_the_first),
            Some("written-names-are-distinct"),
            "call {at} named after its first expression"
        );
        let beside_the_second = selecting(vec![second, the_field()]);
        assert_eq!(
            refused_by(&beside_the_second),
            None,
            "call {at} is not named after its second expression"
        );
    }
}

#[test]
fn append_gives_the_values_of_both_as_a_count_the_data_decide() {
    let (gave, refused) = walked(method(
        "a",
        "Expr.append",
        json!({ "other": column_argument("k") }),
    ));
    assert_eq!(refused, None);
    assert_eq!(gave, gives(Representative::Int64, ResultLength::Counted));
}

#[test]
fn append_upcasts_unless_it_is_told_not_to() {
    let upcast = |other: &str, set: Option<bool>| {
        let mut arguments = json!({ "other": column_argument(other) });
        if let Some(set) = set {
            arguments["upcast"] = json!({ "boolean": set });
        }
        walked(method("a", "Expr.append", arguments)).1
    };
    // A float follows integers, and the integers become floats.
    assert_eq!(upcast("g", None), None);
    assert_eq!(upcast("g", Some(true)), None);
    assert_eq!(
        upcast("g", Some(false)),
        Some(Rule::AppendWithoutUpcastMeetsOneDtype.name())
    );
    // Columns of one dtype need no upcast.
    assert_eq!(upcast("k", Some(false)), None);
}

#[test]
fn append_without_an_upcast_refuses_a_part_of_the_dtype_that_differs() {
    let refused = |receiver: &str, other: &str| {
        walked(method(
            receiver,
            "Expr.append",
            json!({ "other": column_argument(other), "upcast": { "boolean": false } }),
        ))
        .1
    };
    let rule = Some(Rule::AppendWithoutUpcastMeetsOneDtype.name());
    // The precision and the scale of a decimal, and the unit of a `Datetime`.
    assert_eq!(refused("m1", "m3"), rule);
    assert_eq!(refused("t_us", "t_ns"), rule);
    // A `Datetime` with a zone beside one with none is two classes, which the tables refuse.
    assert_eq!(refused("t_us", "z_utc"), Some("polars"));
    // Two zones are refused as two `Datetime` values of different zones are, whatever append is
    // told.
    assert_eq!(
        refused("z_utc", "z_berlin"),
        Some(Rule::MomentsShareAZone.name())
    );
    assert_eq!(refused("m1", "m1"), None);
    assert_eq!(refused("z_utc", "z_utc"), None);
    assert_eq!(refused("t_us", "t_us"), None);
}

#[test]
fn append_without_an_upcast_refuses_a_numeric_literal_without_an_explicit_dtype() {
    // Such a literal has no explicit dtype, and Polars refuses it beside a column of integers.
    let (_, refused) = walked(method(
        "a",
        "Expr.append",
        json!({ "other": integer_literal(1), "upcast": { "boolean": false } }),
    ));
    assert_eq!(refused, Some(Rule::AppendWithoutUpcastMeetsOneDtype.name()));
    let (_, call_with_dtype_in_a_list) = walked(method(
        "a",
        "Expr.append",
        json!({ "other": literal_with_dtype(json!({ "integer": 1 }), "Int64"), "upcast": { "boolean": false } }),
    ));
    assert_eq!(call_with_dtype_in_a_list, None);
}

#[test]
fn extend_constant_gives_the_values_it_follows_and_a_count_the_data_decide() {
    let (gave, refused) = walked(method(
        "a",
        "Expr.extend_constant",
        json!({ "value": integer_literal(0), "n": integer_literal(2) }),
    ));
    assert_eq!(refused, None);
    assert_eq!(gave, gives(Representative::Int64, ResultLength::Counted));
}

#[test]
fn extend_constant_reads_its_count_as_an_unsigned_integer() {
    let counted = |n: Value| {
        walked(method(
            "a",
            "Expr.extend_constant",
            json!({ "value": integer_literal(0), "n": n }),
        ))
        .1
    };
    let rule = Some(Rule::RangeIsValid.name());
    // A non-negative integer, and a float above -1, truncated toward zero.
    assert_eq!(counted(integer_literal(0)), None);
    assert_eq!(counted(integer_literal(2)), None);
    assert_eq!(counted(float_literal(1.5)), None);
    assert_eq!(counted(float_literal(-0.5)), None);
    assert_eq!(counted(string_literal("2")), None);
    // A negative integer, and a float of -1 or below.
    assert_eq!(counted(integer_literal(-1)), rule);
    assert_eq!(counted(float_literal(-1.0)), rule);
    // A float from 2^64 up, which Polars casts to null: Python reads 2^64 as the float
    // 1.8446744073709552e19.
    assert_eq!(counted(float_literal(18_446_744_073_709_551_616.0)), rule);
    assert_eq!(counted(float_literal(3.402_823_466_385_288_6e38)), rule);
    // A string that is no integer, and a null.
    assert_eq!(counted(string_literal("")), rule);
    assert_eq!(counted(string_literal("-1")), rule);
    assert_eq!(counted(string_literal("abc")), rule);
    assert_eq!(
        counted(literal_with_dtype(json!({ "boolean": null }), "Int64")),
        rule
    );
    let null = expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        vec![],
    );
    assert_eq!(counted(null), rule);
}

#[test]
fn extend_constant_reads_a_count_of_the_dtype_it_is_given() {
    let counted = |value: Value, dtype: &str| {
        walked(method(
            "a",
            "Expr.extend_constant",
            json!({ "value": integer_literal(0), "n": literal_with_dtype(value, dtype) }),
        ))
        .1
    };
    let rule = Some(Rule::RangeIsValid.name());
    assert_eq!(counted(json!({ "integer": 3 }), "UInt8"), None);
    assert_eq!(counted(json!({ "integer": 3 }), "Int8"), None);
    assert_eq!(counted(json!({ "integer": -3 }), "Int8"), rule);
    assert_eq!(counted(json!({ "integer": -3 }), "Int64"), rule);
    assert_eq!(counted(json!({ "integer": 3 }), "Float16"), None);
    assert_eq!(counted(json!({ "integer": -128 }), "Float16"), rule);
    assert_eq!(counted(json!({ "float": 1.5 }), "Float32"), None);
    assert_eq!(counted(json!({ "float": -1.5 }), "Float32"), rule);
    assert_eq!(counted(json!({ "float": -1.5 }), "Float64"), rule);
    assert_eq!(
        counted(json!({ "float": 18_446_744_073_709_551_616.0 }), "Float64"),
        rule
    );
}

#[test]
fn extend_constant_reads_the_count_of_a_column_as_the_data_decide() {
    // The count of a column is as many values as it has rows, which the walk does not read.
    let (gave, refused) = walked(method(
        "a",
        "Expr.extend_constant",
        json!({ "value": integer_literal(0), "n": method("k", "Expr.first", json!({})) }),
    ));
    assert_eq!(refused, None);
    assert_eq!(gave, gives(Representative::Int64, ResultLength::Counted));
}

#[test]
fn the_indices_of_the_true_values_of_a_boolean_are_a_count_the_data_decide() {
    let (gave, refused) = walked(method("f", "Expr.arg_true", json!({})));
    assert_eq!(refused, None);
    assert_eq!(gave, gives(Representative::UInt32, ResultLength::Counted));
    for other in ["a", "g", "s"] {
        let (_, refused) = walked(method(other, "Expr.arg_true", json!({})));
        assert!(refused.is_some(), "arg_true of {other}");
    }
}

#[test]
fn two_counted_expressions_that_are_not_as_many_are_refused_where_one_is_a_scalar() {
    // The rows of `a` beside the rows of `k` are as many; a scalar beside a column broadcasts to
    // each row.
    let beside = |first: Value, second: Value| {
        walked(expression_from(
            call("polars.arctan2", json!({ "y": first, "x": second })),
            vec![],
        ))
        .1
    };
    let sum = || method("k", "Expr.sum", json!({}));
    assert_eq!(beside(column_argument("a"), column_argument("k")), None);
    assert_eq!(beside(column_argument("a"), sum()), None);
    assert_eq!(beside(sum(), column_argument("a")), None);
    assert_eq!(beside(sum(), sum()), None);
    // A count the data decide beside the rows of a column is neither a scalar nor as many.
    let head = method("k", "Expr.head", json!({ "n": integer_literal(2) }));
    assert_eq!(
        beside(column_argument("a"), head.clone()),
        Some(Rule::ValuesMeetInCount.name())
    );
    assert_eq!(
        beside(head.clone(), column_argument("a")),
        Some(Rule::ValuesMeetInCount.name())
    );
    assert_eq!(beside(head.clone(), head), None);
}
