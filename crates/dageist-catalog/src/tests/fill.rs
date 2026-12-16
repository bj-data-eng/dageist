use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, Expression, Given, Rule, Start, TimeZonePolicy, Value,
};

use crate::allowed::{
    FillGiven, Opaque, Representative, ShiftFill, Shifted, forbids_fill_given, forbids_shift_fill,
    forbids_unique_bare_key,
};
use crate::call::{fill_given_refused, unique_keys_refused};
use crate::entry;
use crate::fill::{Scalar, bare_scalar, filled_classes, fills, scalar_of};

fn literal(value: Value, dtype: Option<Dtype>) -> Expression {
    let mut arguments = vec![Given::new("value", value)];
    if let Some(dtype) = dtype {
        let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
        arguments.push(Given::new("dtype", Value::Dtype(dtype)));
    }
    Expression::from_parts(
        Start::Call(Call::from_parts("polars.lit", arguments)),
        Vec::new(),
    )
}

/// Only a numeric or Boolean literal without an explicit dtype and with no method after it is
/// Python's bare value: the document writes each other literal as an expression, with its dtype,
/// and Python reads it as one.
#[test]
fn only_a_numeric_or_boolean_literal_without_an_explicit_dtype_is_a_bare_value() {
    assert_eq!(
        bare_scalar(&literal(Value::Integer(1), None)),
        Some(Scalar::Whole)
    );
    assert_eq!(
        bare_scalar(&literal(Value::Float(1.5), None)),
        Some(Scalar::Fraction)
    );
    assert_eq!(
        bare_scalar(&literal(Value::Flag(Some(true)), None)),
        Some(Scalar::Flag)
    );
    for typed in [
        literal(Value::Integer(1), Some(Dtype::Int64)),
        literal(Value::Float(1.5), Some(Dtype::Float64)),
        literal(Value::Flag(Some(true)), Some(Dtype::Boolean)),
    ] {
        assert_eq!(bare_scalar(&typed), None);
    }
    assert_eq!(
        bare_scalar(&literal(Value::String("x".to_owned()), None)),
        None
    );
    let called = Call::from_parts(
        "LazyFrame.fill_null",
        vec![Given::new(
            "value",
            Value::Expression(literal(Value::Integer(1), None)),
        )],
    );
    assert_eq!(scalar_of(&called), Some(Scalar::Whole));
    let strategy = Call::from_parts(
        "LazyFrame.fill_null",
        vec![Given::new("strategy", Value::Choice("zero".to_owned()))],
    );
    assert_eq!(scalar_of(&strategy), None);
}

/// The columns Python's `LazyFrame.fill_null` fills of each Python type, as `lazyframe/frame.py` of
/// Python Polars 2.2.0 picks them: a bool fills the Boolean columns, an int the integers, the
/// floats and the decimals where `matches_supertype` is set and `Int64` where it is not, a float the
/// same and `Float64`, and each the columns of the dtype Null.
#[test]
fn a_bare_value_fills_the_columns_of_its_python_type_and_the_dtype_null() {
    use Representative as R;
    let numbers = [
        R::Int8,
        R::Int16,
        R::Int32,
        R::Int64,
        R::Int128,
        R::UInt8,
        R::UInt16,
        R::UInt32,
        R::UInt64,
        R::Float32,
        R::Float64,
        R::Decimal,
    ];
    let with = |mut classes: Vec<Representative>| {
        classes.push(R::Null);
        classes.sort();
        classes
    };
    let sorted = |mut classes: Vec<Representative>| {
        classes.sort();
        classes
    };
    for scalar in [Scalar::Whole, Scalar::Fraction] {
        assert_eq!(
            sorted(filled_classes(scalar, true)),
            with(numbers.to_vec()),
            "{scalar:?} with a supertype"
        );
    }
    assert_eq!(
        sorted(filled_classes(Scalar::Whole, false)),
        with(vec![R::Int64])
    );
    assert_eq!(
        sorted(filled_classes(Scalar::Fraction, false)),
        with(vec![R::Float64])
    );
    for supertype in [true, false] {
        assert_eq!(
            sorted(filled_classes(Scalar::Flag, supertype)),
            with(vec![R::Boolean])
        );
    }
    // Every other value is an expression, which fills every column.
    for class in Representative::MEASURED {
        for supertype in [true, false] {
            assert!(fills(class, None, supertype));
        }
    }
}

#[test]
fn a_value_and_a_strategy_and_a_limit_are_refused_in_pythons_order() {
    let given = |value, strategy, limit| FillGiven {
        value,
        strategy,
        limit,
    };
    let rule = |given| forbids_fill_given(given).map(|found| found.0);
    let both = Some(Rule::FillNullTakesAValueOrAStrategy);
    assert_eq!(rule(given(true, Some("zero"), false)), both);
    assert_eq!(rule(given(true, Some("forward"), true)), both);
    assert_eq!(rule(given(false, None, false)), both);
    assert_eq!(rule(given(false, None, true)), both);
    let direction = Some(Rule::FillNullLimitNeedsADirection);
    assert_eq!(rule(given(true, None, true)), direction);
    assert_eq!(rule(given(false, Some("zero"), true)), direction);
    assert_eq!(rule(given(false, Some("min"), true)), direction);
    for word in ["forward", "backward"] {
        assert_eq!(rule(given(false, Some(word), true)), None);
        assert_eq!(rule(given(false, Some(word), false)), None);
    }
    assert_eq!(rule(given(true, None, false)), None);
    assert_eq!(rule(given(false, Some("mean"), false)), None);
}

#[test]
fn a_fill_null_given_neither_or_both_is_refused_at_the_call_and_a_limit_at_the_limit() {
    let refused = |id: &'static str, arguments: Vec<Given>| {
        let call = Call::from_parts(id, arguments);
        fill_given_refused(&call, entry(id).expect("an entry")).map(|found| (found.0, found.1))
    };
    let value = || Given::new("value", Value::Expression(literal(Value::Integer(1), None)));
    let strategy = |word: &str| Given::new("strategy", Value::Choice(word.to_owned()));
    let limit = || Given::new("limit", Value::Integer(1));
    for id in ["Expr.fill_null", "LazyFrame.fill_null"] {
        assert_eq!(
            refused(id, vec![]),
            Some((None, Rule::FillNullTakesAValueOrAStrategy))
        );
        assert_eq!(
            refused(id, vec![value(), strategy("zero")]),
            Some((Some("strategy"), Rule::FillNullTakesAValueOrAStrategy))
        );
        assert_eq!(
            refused(id, vec![value(), limit()]),
            Some((Some("limit"), Rule::FillNullLimitNeedsADirection))
        );
        assert_eq!(refused(id, vec![strategy("backward"), limit()]), None);
    }
    assert_eq!(refused("Expr.shift", vec![]), None);
}

#[test]
fn a_bare_numeric_or_boolean_literal_is_refused_as_a_key_of_a_unique_and_one_with_a_dtype_is_not() {
    let keyed = |expression: Expression| {
        let call = Call::from_parts(
            "LazyFrame.unique",
            vec![Given::new(
                "subset",
                Value::Many(vec![Value::Expression(expression)]),
            )],
        );
        unique_keys_refused(&call, entry("LazyFrame.unique").expect("an entry"))
            .map(|found| (found.1, found.2))
    };
    for (value, kind) in [
        (Value::Integer(1), "int"),
        (Value::Float(1.5), "float"),
        (Value::Flag(Some(true)), "bool"),
    ] {
        assert_eq!(
            keyed(literal(value, None)),
            Some(forbids_unique_bare_key(kind))
        );
    }
    assert_eq!(keyed(literal(Value::Integer(1), Some(Dtype::Int64))), None);
}

/// Where the rule of the fill of a shift refuses: a numeric literal without an explicit dtype
/// beside a list, an array, a struct, a binary, a categorical or an enum, a value of any class but
/// `String` and the dtype Null beside a binary, a categorical or an enum, and a value of such a
/// dtype beside every dtype but `String`, the dtype Null and its own, a nested one included; and
/// what it leaves to the tables.
#[test]
fn a_shift_is_refused_a_fill_that_has_no_dtype_in_common_and_the_rest_is_left_to_the_tables() {
    use Representative as R;
    let refused = |shifted, fill| forbids_shift_fill(shifted, fill).is_some();
    let list = Representative::of(&Dtype::List(Box::new(Dtype::Int64))).expect("a class");
    let array = Representative::of(&Dtype::Array(Box::new(Dtype::Int64), 2)).expect("a class");
    let nested = [
        Shifted::Class(list),
        Shifted::Class(array),
        Shifted::Class(R::Struct),
    ];
    let opaque = [Opaque::Binary, Opaque::Categorical, Opaque::Enum];
    // A numeric literal without an explicit dtype is refused beside every nested dtype (a list, an
    // array, a struct) and every dtype of no class (a binary, a categorical, an enum).
    for shifted in nested.into_iter().chain(opaque.map(Shifted::Opaque)) {
        assert!(refused(shifted, ShiftFill::OpenNumber), "{shifted:?}");
    }
    // It is not refused beside a column of a class of the tables, which the tables judge.
    for class in [
        R::Int64,
        R::Float64,
        R::String,
        R::Date,
        R::Boolean,
        R::Null,
    ] {
        assert!(
            !refused(Shifted::Class(class), ShiftFill::OpenNumber),
            "{class:?}"
        );
    }
    // A value of a class beside a nested dtype, a string and the dtype Null among them, is not
    // refused by this rule: it is left to the tables.
    for shifted in nested {
        for class in [R::Int64, R::String, R::Date, R::Null, R::Struct, list] {
            assert!(
                !refused(shifted, ShiftFill::Class(class)),
                "{shifted:?} {class:?}"
            );
        }
    }
    // A value of a class beside a binary, a categorical or an enum has a dtype in common only where
    // it is a string or the dtype Null.
    for shifted in opaque.map(Shifted::Opaque) {
        for class in [
            R::Int64,
            R::Float64,
            R::Boolean,
            R::Date,
            R::Datetime,
            R::Duration,
            R::Time,
        ] {
            assert!(
                refused(shifted, ShiftFill::Class(class)),
                "{shifted:?} {class:?}"
            );
        }
        for class in [R::Struct, list, array] {
            assert!(
                refused(shifted, ShiftFill::Class(class)),
                "{shifted:?} {class:?}"
            );
        }
        assert!(!refused(shifted, ShiftFill::Class(R::String)));
        assert!(!refused(shifted, ShiftFill::Class(R::Null)));
    }
    // A value of a binary, a categorical or an enum fills its own dtype, `String` and the dtype
    // Null, and no other: a null with such an explicit dtype is that value, so a list, an array or
    // a struct is refused it too.
    for fill in opaque {
        for shifted in opaque {
            assert_eq!(
                refused(Shifted::Opaque(shifted), ShiftFill::Opaque(fill)),
                shifted != fill,
                "{shifted:?} {fill:?}"
            );
        }
        for shifted in nested {
            assert!(
                refused(shifted, ShiftFill::Opaque(fill)),
                "{shifted:?} {fill:?}"
            );
        }
        for class in [R::Int64, R::Date, R::Boolean, R::Datetime, R::Decimal] {
            assert!(
                refused(Shifted::Class(class), ShiftFill::Opaque(fill)),
                "{class:?} {fill:?}"
            );
        }
        for class in [R::String, R::Null] {
            assert!(
                !refused(Shifted::Class(class), ShiftFill::Opaque(fill)),
                "{class:?} {fill:?}"
            );
        }
    }
    // The clause names the fill, which the case does not show, in dageist's words.
    let said = forbids_shift_fill(Shifted::Class(R::Struct), ShiftFill::OpenNumber)
        .expect("a struct shifted with a literal without an explicit dtype is refused")
        .1;
    assert_eq!(said, "`fill_value` is a literal without an explicit dtype");
    let said = forbids_shift_fill(Shifted::Opaque(Opaque::Binary), ShiftFill::Class(R::Int64))
        .expect("a `Binary` shifted with an `Int64` fill is refused")
        .1;
    assert_eq!(said, "`fill_value` is `Int64`");
}
