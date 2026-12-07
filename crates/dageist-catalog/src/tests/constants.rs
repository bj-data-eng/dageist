//! What Polars reads of the places and the counts a call is given as constant whole numbers, and
//! the rules and the widths that follow from it, each as the probes of Python Polars 2.2.0 gave it.

use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, Expression, Given, Start, TimeZonePolicy, Value,
};

use crate::allowed::{forbids_an_array_cut_of, forbids_constants, width_of_an_array_cut};
use crate::call::{Constant, constants};
use crate::entry;
use dageist_engine_contract::Rule;

fn literal(number: i64, dtype: Option<Dtype>) -> Expression {
    let mut given = vec![Given::new("value", Value::Integer(number))];
    if let Some(dtype) = dtype {
        let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
        given.push(Given::new("dtype", Value::Dtype(dtype)));
    }
    Expression::from_parts(Start::Call(Call::from_parts("polars.lit", given)), vec![])
}

fn then(expression: Expression, link: Call) -> Expression {
    let (start, mut links) = (expression.start().clone(), expression.links().to_vec());
    links.push(link);
    Expression::from_parts(start, links)
}

fn method(id: &'static str, parameter: &'static str, other: Expression) -> Call {
    Call::from_parts(id, vec![Given::new(parameter, Value::Expression(other))])
}

fn cast(dtype: Dtype) -> Call {
    let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
    Call::from_parts("Expr.cast", vec![Given::new("dtype", Value::Dtype(dtype))])
}

fn read(expression: Expression) -> Constant {
    let call = Call::from_parts(
        "Expr.arr.head",
        vec![Given::new("n", Value::Expression(expression))],
    );
    constants(&call, entry("Expr.arr.head").expect("an entry"))[0].1
}

#[test]
fn a_whole_number_typed_in_a_cast_of_one_and_a_difference_of_them_are_constants() {
    assert_eq!(read(literal(2, None)), Constant::Bare(2));
    assert_eq!(read(literal(2, Some(Dtype::Int8))), Constant::Whole(2));
    assert_eq!(
        read(then(literal(2, None), cast(Dtype::Int64))),
        Constant::Whole(2)
    );
    let difference = then(
        literal(4, None),
        method("Expr.sub", "other", literal(1, None)),
    );
    assert_eq!(read(difference.clone()), Constant::Whole(3));
    let twice = then(difference, method("Expr.sub", "other", literal(1, None)));
    assert_eq!(read(twice), Constant::Whole(2));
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
        // A cast to a whole number reads through it, and an alias or an absolute value does not.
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
fn what_is_no_constant_whole_number_is_refused_and_not_a_panic() {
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
    let column =
        Expression::from_parts(Start::Call(Call::from_parts("polars.col", vec![])), vec![]);
    assert_eq!(read(column.clone()), Constant::NotConstant);
    // A column on the left of a difference is refused before the right side is read.
    assert_eq!(
        read(then(column, method("Expr.sub", "other", literal(1, None)))),
        Constant::NotConstant
    );
}

#[test]
fn a_difference_past_the_whole_numbers_is_none_polars_reads_and_panics_on() {
    // Polars takes the numbers away from one another unchecked, which panics where a build checks
    // for overflow: below the least whole number, past the greatest, and as one is typed in.
    for (left, right) in [(i64::MIN, 1), (i64::MAX, -1), (i64::MIN, i64::MAX)] {
        let difference = then(
            literal(left, None),
            method("Expr.sub", "other", literal(right, None)),
        );
        assert_eq!(read(difference), Constant::NotConstant, "{left} - {right}");
    }
    let typed_in = Call::from_parts("Expr.sub", vec![Given::new("other", Value::Integer(1))]);
    assert_eq!(
        read(then(literal(i64::MIN, None), typed_in)),
        Constant::NotConstant
    );
    // The difference at the edge that does not overflow is a constant.
    assert_eq!(
        read(then(
            literal(i64::MIN + 1, None),
            method("Expr.sub", "other", literal(1, None))
        )),
        Constant::Whole(i64::MIN)
    );
}

fn head(n: Option<Constant>) -> Vec<(&'static str, Constant)> {
    n.map(|constant| ("n", constant)).into_iter().collect()
}

#[test]
fn the_width_of_a_cut_of_an_array_is_what_polars_gave_for_arrays_of_three() {
    let by = |entry: &str, given: &[(&'static str, i64)]| {
        let given: Vec<_> = given
            .iter()
            .map(|(name, number)| (*name, Constant::Bare(*number)))
            .collect();
        width_of_an_array_cut(entry, &given, 3)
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
        width_of_an_array_cut("Expr.arr.head", &head(Some(Constant::NotConstant)), 3),
        None
    );
}

#[test]
fn an_array_cut_as_an_array_is_given_constants_and_a_place_typed_in_is_within_the_width() {
    let set = [("as_array", "true")];
    let rule =
        |entry: &str, given: &[(&'static str, Constant)], options: &[(&str, &str)], width| {
            forbids_constants(entry, given, options, width).map(|(rule, _)| rule)
        };
    assert_eq!(
        rule(
            "Expr.arr.head",
            &head(Some(Constant::Bare(2))),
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
    let place = |number| [("index", Constant::Bare(number))];
    for (number, refused) in [(2, false), (3, true), (5, true), (-3, false), (-4, true)] {
        assert_eq!(
            rule("Expr.arr.get", &place(number), &[], Some(3)),
            refused.then_some(Rule::ArrayPlaceIsInTheWidth),
            "get({number})"
        );
        // Told to give a null beyond the array, the place is the rows' to refuse or not.
        assert_eq!(
            rule(
                "Expr.arr.get",
                &place(number),
                &[("null_on_oob", "true")],
                Some(3)
            ),
            None
        );
    }
    // Another form of the place is refused when the rows run, and a width not known is not read.
    assert_eq!(
        rule(
            "Expr.arr.get",
            &[("index", Constant::Whole(5))],
            &[],
            Some(3)
        ),
        None
    );
    assert_eq!(rule("Expr.arr.get", &place(5), &[], None), None);
}

fn typed(value: Value, dtype: Dtype) -> Expression {
    let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
    Expression::from_parts(
        Start::Call(Call::from_parts(
            "polars.lit",
            vec![
                Given::new("value", value),
                Given::new("dtype", Value::Dtype(dtype)),
            ],
        )),
        vec![],
    )
}

#[test]
fn a_float_or_a_boolean_typed_as_a_whole_number_is_the_number_the_dtype_holds_of_it() {
    // Python Polars 2.2.0 reads `lit(0.9999999, dtype=Int8)` as 0, `lit(127.0, dtype=Int8)` as 127
    // and `lit(True, dtype=Int8)` as 1, for every whole number dtype but the unsigned 128 bits.
    for dtype in [Dtype::Int8, Dtype::UInt8, Dtype::Int64, Dtype::Int128] {
        assert_eq!(
            read(typed(Value::Float(0.999_999_9), dtype.clone())),
            Constant::Whole(0)
        );
        assert_eq!(
            read(typed(Value::Float(127.0), dtype.clone())),
            Constant::Whole(127)
        );
        assert_eq!(
            read(typed(Value::Flag(Some(true)), dtype)),
            Constant::Whole(1)
        );
    }
    for value in [
        Value::Float(1.5),
        Value::Flag(Some(true)),
        Value::Integer(1),
    ] {
        assert_eq!(read(typed(value, Dtype::UInt128)), Constant::NotConstant);
    }
    assert_eq!(
        read(typed(Value::Float(1.0e30), Dtype::Int128)),
        Constant::NotConstant
    );
    assert_eq!(
        read(typed(Value::Float(1.5), Dtype::Float64)),
        Constant::NotConstant
    );
}

#[test]
fn an_array_of_an_element_stored_as_another_dtype_is_not_cut_as_an_array() {
    let set = [("as_array", "true")];
    let array = |element: Dtype| Dtype::Array(Box::new(element), 2);
    for element in [
        Dtype::Date,
        Dtype::Time,
        Dtype::Datetime(dageist_engine_contract::TimeUnit::Microseconds, None),
        Dtype::Duration(dageist_engine_contract::TimeUnit::Microseconds),
        Dtype::Decimal(10, 2),
    ] {
        assert_eq!(
            forbids_an_array_cut_of("Expr.arr.head", &set, &array(element.clone()))
                .map(|(rule, _)| rule),
            Some(Rule::ArrayCutKeepsItsDtype),
            "{element:?}"
        );
        assert_eq!(
            forbids_an_array_cut_of("Expr.arr.head", &[("as_array", "false")], &array(element)),
            None
        );
    }
    for element in [Dtype::Int64, Dtype::String, Dtype::Boolean, Dtype::Float32] {
        assert_eq!(
            forbids_an_array_cut_of("Expr.arr.slice", &set, &array(element)),
            None
        );
    }
    assert_eq!(
        forbids_an_array_cut_of("Expr.arr.get", &set, &array(Dtype::Date)),
        None
    );
}
