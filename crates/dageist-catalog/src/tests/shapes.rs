//! The rules of the dimensions of `reshape` and of what `hist` is given.

use dageist_engine_contract::{Call, NamedArgument, Rule, Value};

use crate::call::{
    hist_bin_count_refused, hist_given_refused, hist_list_null_refused, hist_list_type_refused,
    reshape_dimensions_refused, reshape_keeps_the_count,
};

fn reshape(dimensions: &[i64]) -> Call {
    Call::from_parts(
        "Expr.reshape",
        vec![NamedArgument::new(
            "dimensions",
            Value::List(dimensions.iter().copied().map(Value::Integer).collect()),
        )],
    )
}

fn refused(dimensions: &[i64]) -> Option<(&'static str, Rule)> {
    reshape_dimensions_refused(&reshape(dimensions)).map(|(at, rule, _)| (at, rule))
}

#[test]
fn dimensions_that_polars_cannot_take_are_refused_at_the_parameter() {
    let at = Some(("dimensions", Rule::ReshapeDimensionsAreValid));
    for dimensions in [
        &[][..],
        &[2, -1],
        &[-1, -1],
        &[4_294_967_296],
        &[65_536, 65_536],
        // The product of the first two passes what a column holds, though the whole is 0.
        &[4_294_967_296, 0],
        &[65_536, 65_536, 0],
        // In the 64 bits of Polars' index the product wraps to 2.
        &[-1, 6_148_914_691_236_517_206, 3],
    ] {
        assert_eq!(refused(dimensions), at, "{dimensions:?}");
    }
    for dimensions in [
        &[-1][..],
        &[-2],
        &[0],
        &[4_294_967_295],
        &[4_294_967_295, 1],
        &[-1, 4_294_967_295],
        &[0, 4_294_967_295],
        &[3, 0, 4_294_967_295],
    ] {
        assert_eq!(refused(dimensions), None, "{dimensions:?}");
    }
}

#[test]
fn one_inferred_dimension_alone_or_beside_one_keeps_the_values() {
    for dimensions in [&[-1][..], &[-2], &[-1, 1]] {
        assert!(reshape_keeps_the_count(dimensions), "{dimensions:?}");
    }
    for dimensions in [&[3][..], &[1], &[-1, 2], &[-1, 1, 1], &[3, 1], &[]] {
        assert!(!reshape_keeps_the_count(dimensions), "{dimensions:?}");
    }
}

fn hist(bins: Option<Vec<Value>>, bin_count: Option<i64>) -> Call {
    let mut arguments = Vec::new();
    if let Some(bins) = bins {
        arguments.push(NamedArgument::new("bins", Value::List(bins)));
    }
    if let Some(count) = bin_count {
        arguments.push(NamedArgument::new("bin_count", Value::Integer(count)));
    }
    Call::from_parts("Expr.hist", arguments)
}

fn integers(edges: &[i64]) -> Vec<Value> {
    edges.iter().copied().map(Value::Integer).collect()
}

#[test]
fn a_count_of_bins_past_what_a_column_holds_is_refused() {
    for count in [-1, 4_294_967_296] {
        assert_eq!(
            hist_bin_count_refused(&hist(None, Some(count))).map(|(rule, _)| rule),
            Some(Rule::RangeIsValid),
            "{count}"
        );
    }
    for count in [0, 4_294_967_295] {
        assert_eq!(
            hist_bin_count_refused(&hist(None, Some(count))),
            None,
            "{count}"
        );
    }
}

#[test]
fn a_list_of_edges_that_python_or_polars_refuses_is_refused() {
    let null = Value::Boolean(None);
    // Python's `Series` takes a list whose first edge is a float as floats, refuses a float where
    // the first edge is an integer, and Polars refuses a null and edges that do not increase as
    // `Float64`.
    let refused = |edges: Vec<Value>| {
        let call = hist(Some(edges), None);
        hist_list_type_refused(&call)
            .or_else(|| hist_list_null_refused(&call))
            .or_else(|| hist_given_refused(&call))
            .map(|(rule, _)| rule)
    };
    for edges in [
        vec![Value::Integer(0), Value::Float(2.5)],
        vec![Value::Integer(1), null.clone()],
        vec![null],
        integers(&[2, 1]),
        integers(&[1, 1]),
        integers(&[1 << 53, (1 << 53) + 1]),
    ] {
        assert_eq!(
            refused(edges.clone()),
            Some(Rule::HistBinsIncrease),
            "{edges:?}"
        );
    }
    for edges in [
        Vec::new(),
        integers(&[2]),
        integers(&[0, 2]),
        vec![Value::Float(2.5), Value::Integer(3)],
    ] {
        assert_eq!(refused(edges.clone()), None, "{edges:?}");
    }
}

#[test]
fn bins_beside_a_count_of_bins_are_refused() {
    let call = hist(Some(integers(&[0, 2])), Some(3));
    assert_eq!(
        hist_given_refused(&call).map(|(rule, _)| rule),
        Some(Rule::HistTakesBinsOrABinCount)
    );
}
