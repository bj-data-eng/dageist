//! The rule of the dimensions of `reshape`.

use dageist_engine_contract::{Call, NamedArgument, Rule, Value};

use crate::call::{reshape_dimensions_refused, reshape_keeps_the_count};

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
