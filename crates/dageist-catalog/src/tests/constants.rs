//! What Polars reads of the indices and the counts a call is given as constant integers, and the
//! rules and the widths that follow from it, each as the probes of Python Polars 2.2.0 gave it.

use dageist_engine_contract::{
    Call, Categories, DocumentDtype, Dtype, EnumCategories, Expression, Field, NamedArgument, Root,
    TimeZonePolicy, Value,
};

use crate::allowed::{
    ResultDtype, forbids_constants, forbids_receiver_with_options, width_of_an_array_slice,
};
use crate::call::{Constant, constants};
use crate::entry;
use dageist_engine_contract::Rule;

fn literal(integer: i64, dtype: Option<Dtype>) -> Expression {
    let mut given = vec![NamedArgument::new("value", Value::Integer(integer))];
    if let Some(dtype) = dtype {
        let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
        given.push(NamedArgument::new("dtype", Value::Dtype(dtype)));
    }
    Expression::from_parts(Root::Call(Call::from_parts("polars.lit", given)), vec![])
}

fn then(expression: Expression, method: Call) -> Expression {
    let (root, mut methods) = (expression.root().clone(), expression.methods().to_vec());
    methods.push(method);
    Expression::from_parts(root, methods)
}

fn method(id: &'static str, parameter: &'static str, other: Expression) -> Call {
    Call::from_parts(
        id,
        vec![NamedArgument::new(parameter, Value::Expression(other))],
    )
}

fn cast(dtype: Dtype) -> Call {
    let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
    Call::from_parts(
        "Expr.cast",
        vec![NamedArgument::new("dtype", Value::Dtype(dtype))],
    )
}

fn read(expression: Expression) -> Constant {
    let call = Call::from_parts(
        "Expr.arr.head",
        vec![NamedArgument::new("n", Value::Expression(expression))],
    );
    constants(&call, entry("Expr.arr.head").expect("an entry"))[0].1
}

#[test]
fn an_integer_literal_a_cast_to_an_integer_dtype_and_a_difference_of_them_are_constants() {
    assert_eq!(read(literal(2, None)), Constant::LiteralWithoutDtype(2));
    assert_eq!(read(literal(2, Some(Dtype::Int8))), Constant::Integer(2));
    assert_eq!(
        read(then(literal(2, None), cast(Dtype::Int64))),
        Constant::Integer(2)
    );
    let difference = then(
        literal(4, None),
        method("Expr.sub", "other", literal(1, None)),
    );
    assert_eq!(read(difference.clone()), Constant::Integer(3));
    let twice = then(difference, method("Expr.sub", "other", literal(1, None)));
    assert_eq!(read(twice), Constant::Integer(2));
}

#[test]
fn a_calculation_by_any_other_operator_is_what_polars_panics_on() {
    for operator in [
        "Expr.add",
        "Expr.mul",
        "Expr.floordiv",
        "Expr.truncdiv",
        "Expr.mod",
        "Expr.eq",
        "Expr.lt",
    ] {
        let calculated = then(
            literal(1, None),
            method(operator, "other", literal(1, None)),
        );
        assert_eq!(
            read(calculated.clone()),
            Constant::Calculation,
            "{operator}"
        );
        // A cast to an integer dtype reads through it, and an alias or an absolute value does not.
        assert_eq!(
            read(then(calculated, cast(Dtype::Int64))),
            Constant::Calculation,
            "{operator}"
        );
    }
    let sum = then(
        literal(1, None),
        method("Expr.add", "other", literal(1, None)),
    );
    assert_eq!(
        read(then(
            literal(1, None),
            method("Expr.sub", "other", sum.clone())
        )),
        Constant::Calculation
    );
    assert_eq!(
        read(then(sum, method("Expr.sub", "other", literal(1, None)))),
        Constant::Calculation
    );
}

#[test]
fn what_is_no_constant_integer_is_refused_and_not_a_panic() {
    assert_eq!(
        read(literal(2, Some(Dtype::Float64))),
        Constant::NotConstant
    );
    assert_eq!(
        read(then(literal(2, None), cast(Dtype::Float64))),
        Constant::NotConstant
    );
    assert_eq!(
        read(then(literal(2, None), Call::from_parts("Expr.abs", vec![]))),
        Constant::NotConstant
    );
    let column = Expression::from_parts(Root::Call(Call::from_parts("polars.col", vec![])), vec![]);
    assert_eq!(read(column.clone()), Constant::NotConstant);
    // A column on the left of a difference is refused before the right side is read.
    assert_eq!(
        read(then(column, method("Expr.sub", "other", literal(1, None)))),
        Constant::NotConstant
    );
}

#[test]
fn a_difference_out_of_the_integer_range_is_no_constant_and_polars_panics_on_it() {
    // Polars subtracts the integers unchecked, which panics where a build checks for overflow:
    // below the least integer, above the greatest, and as one is written as a literal.
    for (left, right) in [(i64::MIN, 1), (i64::MAX, -1), (i64::MIN, i64::MAX)] {
        let difference = then(
            literal(left, None),
            method("Expr.sub", "other", literal(right, None)),
        );
        assert_eq!(read(difference), Constant::NotConstant, "{left} - {right}");
    }
    let sub_of_an_integer = Call::from_parts(
        "Expr.sub",
        vec![NamedArgument::new("other", Value::Integer(1))],
    );
    assert_eq!(
        read(then(literal(i64::MIN, None), sub_of_an_integer)),
        Constant::NotConstant
    );
    // The difference at the edge that does not overflow is a constant.
    assert_eq!(
        read(then(
            literal(i64::MIN + 1, None),
            method("Expr.sub", "other", literal(1, None))
        )),
        Constant::Integer(i64::MIN)
    );
}

fn head(n: Option<Constant>) -> Vec<(&'static str, Constant)> {
    n.map(|constant| ("n", constant)).into_iter().collect()
}

#[test]
fn the_width_of_a_slice_of_an_array_is_what_polars_gave_for_arrays_of_three() {
    let by = |entry: &str, given: &[(&'static str, i64)]| {
        let given: Vec<_> = given
            .iter()
            .map(|(name, integer)| (*name, Constant::LiteralWithoutDtype(*integer)))
            .collect();
        width_of_an_array_slice(entry, &given, 3)
    };
    for (n, width) in [(5, 3), (0, 0), (-1, 2), (2, 2)] {
        assert_eq!(by("Expr.arr.head", &[("n", n)]), Some(width), "head {n}");
    }
    for (n, width) in [(5, 3), (-1, 2), (2, 2)] {
        assert_eq!(by("Expr.arr.tail", &[("n", n)]), Some(width), "tail {n}");
    }
    for (offset, length, width) in [
        (1, 5, 2),
        (-1, 2, 1),
        (5, 2, 0),
        (0, 0, 0),
        (1, 2, 2),
        (1, -1, 2),
    ] {
        assert_eq!(
            by("Expr.arr.slice", &[("offset", offset), ("length", length)]),
            Some(width),
            "slice {offset} {length}"
        );
    }
    // A length left to its default runs to the end, and a count left to its default is five.
    assert_eq!(by("Expr.arr.slice", &[("offset", 1)]), Some(2));
    assert_eq!(by("Expr.arr.head", &[]), Some(3));
    assert_eq!(
        width_of_an_array_slice("Expr.arr.head", &head(Some(Constant::NotConstant)), 3),
        None
    );
}

#[test]
fn an_array_sliced_as_an_array_is_given_constants_and_a_literal_index_is_within_the_width() {
    let set = [("as_array", "true")];
    let rule =
        |entry: &str, given: &[(&'static str, Constant)], options: &[(&str, &str)], width| {
            forbids_constants(entry, given, options, width).map(|(rule, _)| rule)
        };
    assert_eq!(
        rule(
            "Expr.arr.head",
            &head(Some(Constant::LiteralWithoutDtype(2))),
            &set,
            Some(3)
        ),
        None
    );
    assert_eq!(
        rule(
            "Expr.arr.head",
            &head(Some(Constant::Calculation)),
            &set,
            Some(3)
        ),
        Some(Rule::ArrayCutIsOfAConstant)
    );
    assert_eq!(
        rule("Expr.arr.tail", &[("n", Constant::NotConstant)], &set, None),
        Some(Rule::ArrayCutIsOfAConstant)
    );
    assert_eq!(
        rule(
            "Expr.arr.head",
            &head(Some(Constant::Calculation)),
            &[("as_array", "false")],
            Some(3)
        ),
        None
    );
    let index = |integer| [("index", Constant::LiteralWithoutDtype(integer))];
    for (integer, refused) in [(2, false), (3, true), (5, true), (-3, false), (-4, true)] {
        assert_eq!(
            rule("Expr.arr.get", &index(integer), &[], Some(3)),
            refused.then_some(Rule::ArrayPlaceIsInTheWidth),
            "get({integer})"
        );
        // Told to give a null out of bounds of the array, the index is the data's to refuse or not.
        assert_eq!(
            rule(
                "Expr.arr.get",
                &index(integer),
                &[("null_on_oob", "true")],
                Some(3)
            ),
            None
        );
    }
    // Another form of the index is refused at execution, and a width not known is not read.
    assert_eq!(
        rule(
            "Expr.arr.get",
            &[("index", Constant::Integer(5))],
            &[],
            Some(3)
        ),
        None
    );
    assert_eq!(rule("Expr.arr.get", &index(5), &[], None), None);
}

fn literal_with_dtype(value: Value, dtype: Dtype) -> Expression {
    let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
    Expression::from_parts(
        Root::Call(Call::from_parts(
            "polars.lit",
            vec![
                NamedArgument::new("value", value),
                NamedArgument::new("dtype", Value::Dtype(dtype)),
            ],
        )),
        vec![],
    )
}

#[test]
fn a_float_or_a_boolean_with_an_integer_dtype_is_the_integer_the_dtype_holds_of_it() {
    // Python Polars 2.2.0 takes `lit(0.9999999, dtype=Int8)` as 0, `lit(127.0, dtype=Int8)` as 127
    // and `lit(True, dtype=Int8)` as 1, for every integer dtype but `UInt128`.
    for dtype in [Dtype::Int8, Dtype::UInt8, Dtype::Int64, Dtype::Int128] {
        assert_eq!(
            read(literal_with_dtype(Value::Float(0.999_999_9), dtype.clone())),
            Constant::Integer(0)
        );
        assert_eq!(
            read(literal_with_dtype(Value::Float(127.0), dtype.clone())),
            Constant::Integer(127)
        );
        assert_eq!(
            read(literal_with_dtype(Value::Boolean(Some(true)), dtype)),
            Constant::Integer(1)
        );
    }
    for value in [
        Value::Float(1.5),
        Value::Boolean(Some(true)),
        Value::Integer(1),
    ] {
        assert_eq!(
            read(literal_with_dtype(value, Dtype::UInt128)),
            Constant::NotConstant
        );
    }
    assert_eq!(
        read(literal_with_dtype(Value::Float(1.0e30), Dtype::Int128)),
        Constant::NotConstant
    );
    assert_eq!(
        read(literal_with_dtype(Value::Float(1.5), Dtype::Float64)),
        Constant::NotConstant
    );
}

#[test]
fn an_array_of_an_inner_dtype_stored_as_another_dtype_is_not_sliced_as_an_array() {
    let set = [("as_array", "true")];
    let array = |element: Dtype| Dtype::Array(Box::new(element), 2);
    for element in [
        Dtype::Date,
        Dtype::Time,
        Dtype::Datetime(dageist_engine_contract::TimeUnit::Microseconds, None),
        Dtype::Duration(dageist_engine_contract::TimeUnit::Microseconds),
        Dtype::Decimal(10, 2),
        Dtype::Categorical(Categories::global()),
        Dtype::Enum(EnumCategories::listed_of(vec!["a".to_owned()])),
        Dtype::List(Box::new(Dtype::Date)),
        array(Dtype::Enum(EnumCategories::listed_of(vec!["a".to_owned()]))),
        Dtype::Struct(vec![
            Field::new("x", Dtype::Int64),
            Field::new("y", Dtype::Time),
        ]),
        Dtype::List(Box::new(Dtype::Struct(vec![Field::new(
            "x",
            Dtype::Categorical(Categories::global()),
        )]))),
        unclassified("Map"),
        unclassified("Extension"),
        of_unknown_categories(array(Dtype::Categorical(Categories::global()))),
    ] {
        assert_eq!(
            forbids_receiver_with_options("Expr.arr.head", &set, &array(element.clone())),
            Some(Rule::ArrayCutKeepsItsDtype),
            "{element:?}"
        );
        assert_eq!(
            forbids_receiver_with_options(
                "Expr.arr.head",
                &[("as_array", "false")],
                &array(element)
            ),
            None
        );
    }
    for element in [
        Dtype::Int64,
        Dtype::String,
        Dtype::Boolean,
        Dtype::Float32,
        Dtype::Binary,
        Dtype::Null,
        unclassified("?"),
        Dtype::List(Box::new(Dtype::Int64)),
        array(Dtype::String),
        Dtype::Struct(vec![
            Field::new("x", Dtype::Int64),
            Field::new("y", Dtype::String),
        ]),
    ] {
        assert_eq!(
            forbids_receiver_with_options("Expr.arr.slice", &set, &array(element)),
            None
        );
    }
    assert_eq!(
        forbids_receiver_with_options("Expr.arr.get", &set, &array(Dtype::Date)),
        None
    );
}

#[test]
fn a_linear_interpolate_of_an_array_of_an_inner_dtype_stored_as_another_dtype_is_refused() {
    let array = |element: Dtype| Dtype::Array(Box::new(element), 2);
    let linear = [("method", "linear")];
    let nearest = [("method", "nearest")];
    for element in [
        Dtype::Date,
        Dtype::Decimal(10, 2),
        Dtype::Categorical(Categories::global()),
        array(Dtype::Time),
        Dtype::List(Box::new(Dtype::Struct(vec![Field::new(
            "x",
            Dtype::Duration(dageist_engine_contract::TimeUnit::Microseconds),
        )]))),
        unclassified("Map"),
    ] {
        for options in [&[][..], &linear] {
            assert_eq!(
                forbids_receiver_with_options("Expr.interpolate", options, &array(element.clone()))
                    .map(Rule::name),
                Some("array-interpolate-keeps-its-dtype"),
                "{element:?}"
            );
        }
        assert_eq!(
            forbids_receiver_with_options("Expr.interpolate", &nearest, &array(element.clone())),
            None
        );
        // Polars gives a `List` column back as it is.
        assert_eq!(
            forbids_receiver_with_options("Expr.interpolate", &[], &Dtype::List(Box::new(element))),
            None
        );
    }
    for element in [Dtype::Int64, Dtype::String, Dtype::Boolean, Dtype::Binary] {
        assert_eq!(
            forbids_receiver_with_options("Expr.interpolate", &[], &array(element)),
            None
        );
    }
    assert_eq!(
        forbids_receiver_with_options("Expr.interpolate", &[], &Dtype::Date),
        None
    );
}

/// `dtype` as the walk holds it where the categories that it holds are not known.
fn of_unknown_categories(dtype: Dtype) -> Dtype {
    ResultDtype::of_dtype(Dtype::Array(Box::new(dtype), 2))
        .with_unknown_categories()
        .into_dtype()
        .and_then(|shape| match shape {
            Dtype::Array(inner, _) => Some(*inner),
            _ => None,
        })
        .expect("the shape of an array of arrays of categories")
}

/// A dtype that dageist has no variant of, by the name Polars gives it.
fn unclassified(name: &str) -> Dtype {
    Dtype::Unclassified {
        name: name.to_owned(),
        display: name.to_owned(),
    }
}
