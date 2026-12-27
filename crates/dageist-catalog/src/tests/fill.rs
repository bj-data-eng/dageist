use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, Expression, Field, NamedArgument, Root, Rule, TimeUnit,
    TimeZonePolicy, Value,
};

use crate::allowed::{
    FillGiven, Inner, Opaque, Representative, ShiftFill, Shifted, forbids_fill_given,
    forbids_shift_fill, forbids_unique_key_without_dtype,
};
use crate::call::{fill_given_refused, unique_keys_refused};
use crate::entry;
use crate::fill::{Scalar, filled_classes, fills, scalar_of, scalar_without_dtype};

fn literal(value: Value, dtype: Option<Dtype>) -> Expression {
    let mut arguments = vec![NamedArgument::new("value", value)];
    if let Some(dtype) = dtype {
        let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
        arguments.push(NamedArgument::new("dtype", Value::Dtype(dtype)));
    }
    Expression::from_parts(
        Root::Call(Call::from_parts("polars.lit", arguments)),
        Vec::new(),
    )
}

/// Only a numeric or Boolean literal without an explicit dtype and with no method after it is
/// Python's bare value: the document writes each other literal as an expression, with its dtype,
/// and Python reads it as one.
#[test]
fn only_a_numeric_or_boolean_literal_without_an_explicit_dtype_is_a_scalar_without_dtype() {
    assert_eq!(
        scalar_without_dtype(&literal(Value::Integer(1), None)),
        Some(Scalar::Integer)
    );
    assert_eq!(
        scalar_without_dtype(&literal(Value::Float(1.5), None)),
        Some(Scalar::Float)
    );
    assert_eq!(
        scalar_without_dtype(&literal(Value::Boolean(Some(true)), None)),
        Some(Scalar::Boolean)
    );
    for literal_with_dtype in [
        literal(Value::Integer(1), Some(Dtype::Int64)),
        literal(Value::Float(1.5), Some(Dtype::Float64)),
        literal(Value::Boolean(Some(true)), Some(Dtype::Boolean)),
    ] {
        assert_eq!(scalar_without_dtype(&literal_with_dtype), None);
    }
    assert_eq!(
        scalar_without_dtype(&literal(Value::String("x".to_owned()), None)),
        None
    );
    let called = Call::from_parts(
        "LazyFrame.fill_null",
        vec![NamedArgument::new(
            "value",
            Value::Expression(literal(Value::Integer(1), None)),
        )],
    );
    assert_eq!(scalar_of(&called), Some(Scalar::Integer));
    let strategy = Call::from_parts(
        "LazyFrame.fill_null",
        vec![NamedArgument::new(
            "strategy",
            Value::Choice("zero".to_owned()),
        )],
    );
    assert_eq!(scalar_of(&strategy), None);
}

/// The columns Python's `LazyFrame.fill_null` fills of each Python type, as `lazyframe/frame.py` of
/// Python Polars 2.2.0 picks them: a bool fills the Boolean columns, an int the integers, the
/// floats and the decimals where `matches_supertype` is set and `Int64` where it is not, a float
/// the same and `Float64`, and each the columns of the dtype Null.
#[test]
fn a_scalar_without_dtype_fills_the_columns_of_its_python_type_and_the_dtype_null() {
    use Representative as R;
    let numeric_classes = [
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
    for scalar in [Scalar::Integer, Scalar::Float] {
        assert_eq!(
            sorted(filled_classes(scalar, true)),
            with(numeric_classes.to_vec()),
            "{scalar:?} with a supertype"
        );
    }
    assert_eq!(
        sorted(filled_classes(Scalar::Integer, false)),
        with(vec![R::Int64])
    );
    assert_eq!(
        sorted(filled_classes(Scalar::Float, false)),
        with(vec![R::Float64])
    );
    for supertype in [true, false] {
        assert_eq!(
            sorted(filled_classes(Scalar::Boolean, supertype)),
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
    let refused = |id: &'static str, arguments: Vec<NamedArgument>| {
        let call = Call::from_parts(id, arguments);
        fill_given_refused(&call, entry(id).expect("an entry")).map(|found| (found.0, found.1))
    };
    let value = || NamedArgument::new("value", Value::Expression(literal(Value::Integer(1), None)));
    let strategy = |word: &str| NamedArgument::new("strategy", Value::Choice(word.to_owned()));
    let limit = || NamedArgument::new("limit", Value::Integer(1));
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
fn a_numeric_or_boolean_literal_without_dtype_is_refused_as_a_key_of_a_unique_and_one_with_a_dtype_is_not()
 {
    let keyed = |expression: Expression| {
        let call = Call::from_parts(
            "LazyFrame.unique",
            vec![NamedArgument::new(
                "subset",
                Value::List(vec![Value::Expression(expression)]),
            )],
        );
        unique_keys_refused(&call, entry("LazyFrame.unique").expect("an entry"))
            .map(|found| (found.1, found.2))
    };
    for (value, kind) in [
        (Value::Integer(1), "int"),
        (Value::Float(1.5), "float"),
        (Value::Boolean(Some(true)), "bool"),
    ] {
        assert_eq!(
            keyed(literal(value, None)),
            Some(forbids_unique_key_without_dtype(kind))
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
    let opaque = [Opaque::Categorical, Opaque::Enum];
    // A binary, a categorical and an enum have a dtype in common with strings, nulls and their own
    // alone.
    let binary = Shifted::Class(R::Binary);
    let own_alone = [
        binary,
        Shifted::Opaque(Opaque::Categorical),
        Shifted::Opaque(Opaque::Enum),
    ];
    // A numeric literal without an explicit dtype is refused beside every nested dtype (a list, an
    // array, a struct), a binary, a categorical and an enum.
    for shifted in nested.into_iter().chain(own_alone) {
        assert!(
            refused(shifted, ShiftFill::LiteralWithoutDtype),
            "{shifted:?}"
        );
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
            !refused(Shifted::Class(class), ShiftFill::LiteralWithoutDtype),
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
    for shifted in own_alone {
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
    // A value of a binary fills a binary, `String` and the dtype Null, and no other.
    assert!(!refused(binary, ShiftFill::Class(R::Binary)));
    for shifted in nested.into_iter().chain(opaque.map(Shifted::Opaque)) {
        assert!(refused(shifted, ShiftFill::Class(R::Binary)), "{shifted:?}");
    }
    for class in [R::Int64, R::Date, R::Boolean, R::Datetime, R::Decimal] {
        assert!(
            refused(Shifted::Class(class), ShiftFill::Class(R::Binary)),
            "{class:?}"
        );
    }
    for class in [R::String, R::Null] {
        assert!(
            !refused(Shifted::Class(class), ShiftFill::Class(R::Binary)),
            "{class:?}"
        );
    }
    // A value of a categorical or an enum fills its own dtype, `String` and the dtype Null, and
    // no other: a null with such an explicit dtype is that value, so a list, an array or a struct
    // is refused it too.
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
        for class in [
            R::Binary,
            R::Int64,
            R::Date,
            R::Boolean,
            R::Datetime,
            R::Decimal,
        ] {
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
    let said = forbids_shift_fill(Shifted::Class(R::Struct), ShiftFill::LiteralWithoutDtype)
        .expect("a struct shifted with a literal without an explicit dtype is refused")
        .1;
    assert_eq!(said, "`fill_value` is a literal without an explicit dtype");
    let said = forbids_shift_fill(binary, ShiftFill::Class(R::Int64))
        .expect("a `Binary` shifted with an `Int64` fill is refused")
        .1;
    assert_eq!(said, "`fill_value` is `Int64`");
    // A fill held as a dtype is judged as its class: a `String` and a `Null` are taken by a
    // `Binary`, another dtype is not, and a dtype that no class stands for is left to the
    // tables.
    assert!(forbids_shift_fill(binary, ShiftFill::Dtype(&Dtype::Int64)).is_some());
    assert!(forbids_shift_fill(binary, ShiftFill::Dtype(&Dtype::String)).is_none());
    assert!(forbids_shift_fill(binary, ShiftFill::Dtype(&Dtype::Null)).is_none());
    let unclassified = Dtype::Unclassified {
        name: "Categorical".to_owned(),
        display: "Categorical".to_owned(),
    };
    assert!(forbids_shift_fill(binary, ShiftFill::Dtype(&unclassified)).is_none());
}

/// The clause of a shifted `Binary` names the fill by the dtype given where the caller holds it,
/// and by its class alone where it does not, with no time unit, time zone, precision, scale, field
/// or width that was not given.
#[test]
fn the_clause_of_a_shift_fill_names_the_dtype_given_or_the_class_alone() {
    use Representative as R;
    let said = |class, given: Option<Dtype>| {
        let fill = match &given {
            Some(dtype) => ShiftFill::Dtype(dtype),
            None => ShiftFill::Class(class),
        };
        forbids_shift_fill(Shifted::Class(R::Binary), fill)
            .expect("a `Binary` shifted with a fill of another dtype is refused")
            .1
    };
    let zoned = |unit, zone: &str| Dtype::Datetime(unit, Some(zone.to_owned()));
    assert_eq!(
        said(
            R::DatetimeZoned,
            Some(zoned(TimeUnit::Nanoseconds, "Asia/Tokyo"))
        ),
        "`fill_value` is `Datetime(ns, Asia/Tokyo)`"
    );
    assert_eq!(
        said(
            R::Datetime,
            Some(Dtype::Datetime(TimeUnit::Milliseconds, None))
        ),
        "`fill_value` is `Datetime(ms)`"
    );
    assert_eq!(
        said(R::Duration, Some(Dtype::Duration(TimeUnit::Nanoseconds))),
        "`fill_value` is `Duration(ns)`"
    );
    assert_eq!(
        said(R::Decimal, Some(Dtype::Decimal(38, 10))),
        "`fill_value` is `Decimal(38, 10)`"
    );
    assert_eq!(
        said(
            R::Struct,
            Some(Dtype::Struct(vec![Field::new("a", Dtype::Int64)]))
        ),
        "`fill_value` is `Struct(a: Int64)`"
    );
    assert_eq!(
        said(
            R::Array(Inner::Int64),
            Some(Dtype::Array(Box::new(Dtype::Int64), 3))
        ),
        "`fill_value` is `Array(Int64, 3)`"
    );
    // Where only the class is known, the clause says the class and states no parameter.
    assert_eq!(said(R::DatetimeZoned, None), "`fill_value` is `Datetime`");
    assert_eq!(said(R::Datetime, None), "`fill_value` is `Datetime`");
    assert_eq!(said(R::Duration, None), "`fill_value` is `Duration`");
    assert_eq!(said(R::Decimal, None), "`fill_value` is `Decimal`");
    assert_eq!(said(R::Struct, None), "`fill_value` is `Struct`");
    assert_eq!(
        said(R::List(Inner::DatetimeZoned), None),
        "`fill_value` is `List(Datetime)`"
    );
    assert_eq!(
        said(R::Array(Inner::Decimal), None),
        "`fill_value` is `Array(Decimal)`"
    );
    // A class that is one dtype keeps its name.
    for (class, clause) in [
        (R::Int8, "`fill_value` is `Int8`"),
        (R::UInt128, "`fill_value` is `UInt128`"),
        (R::Float16, "`fill_value` is `Float16`"),
        (R::Boolean, "`fill_value` is `Boolean`"),
        (R::Date, "`fill_value` is `Date`"),
        (R::Time, "`fill_value` is `Time`"),
        (R::List(Inner::Int64), "`fill_value` is `List(Int64)`"),
        (R::Array(Inner::Boolean), "`fill_value` is `Array(Boolean)`"),
    ] {
        assert_eq!(said(class, None), clause);
    }
}
