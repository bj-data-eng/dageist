//! The words of the refusals that name a kind of argument, and of the one that passes Polars' error
//! as Polars' reason, each written here by hand as the whole text of the message.

use dageist_engine_contract::BuildError;
use polars::prelude::{col, lit};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, function, many, method, sample, step, string};

/// The parameter, the words of what it takes and the words of what was found of a wrong kind.
fn wrong(error: &BuildError) -> (&str, &str, &str) {
    match error {
        BuildError::WrongKind {
            parameter,
            expected,
            found,
        } => (parameter.as_ref(), expected.as_ref(), found.as_ref()),
        other => panic!("not a wrong kind: {other:?}"),
    }
}

/// The error Polars gave, which the refusal passes as its own, and its words.
fn polars_error(error: &BuildError) -> (&polars::prelude::PolarsError, String) {
    use std::error::Error;
    let BuildError::Rejected(rejected) = error else {
        panic!("not Polars' error: {error:?}");
    };
    let source = rejected
        .source()
        .and_then(|source| source.downcast_ref::<polars::prelude::PolarsError>())
        .expect("the error of Polars");
    (source, rejected.to_string())
}

#[test]
fn a_week_mask_that_is_no_list_names_a_list_of_booleans() {
    let given = Arguments::new().with("week_mask", Argument::Integer(1));
    let refused = method("Expr.dt.is_business_day", col("d"), &given).expect_err("an integer");
    assert_eq!(
        wrong(&refused),
        ("week_mask", "a list of Booleans", "an integer")
    );
}

#[test]
fn the_indices_of_nth_that_are_no_list_name_a_list_of_integers() {
    let given = Arguments::new().with("indices", string("a"));
    let refused = function("polars.nth", &given).expect_err("a string");
    assert_eq!(
        wrong(&refused),
        ("indices", "a list of integers", "a string")
    );
}

#[test]
fn the_names_of_fields_that_are_no_list_name_a_list_of_strings() {
    let given = Arguments::new().with("names", Argument::Integer(1));
    let refused = method("Expr.struct.rename_fields", col("s"), &given).expect_err("an integer");
    assert_eq!(
        wrong(&refused),
        ("names", "a list of strings", "an integer")
    );
}

#[test]
fn a_parameter_that_takes_an_integer_or_a_float_names_both() {
    let base = Arguments::new().with("base", string("e"));
    let refused = method("Expr.entropy", col("f"), &base).expect_err("a string");
    assert_eq!(
        wrong(&refused),
        ("base", "an integer or a float", "a string")
    );
    let decay = Arguments::new().with("com", string("a"));
    let refused = method("Expr.ewm_mean", col("x"), &decay).expect_err("a string");
    assert_eq!(
        wrong(&refused),
        ("com", "an integer or a float", "a string")
    );
}

#[test]
fn sort_directions_of_another_length_name_a_list_of_booleans() {
    let given = Arguments::new()
        .with("by", many(vec![Argument::Expression(col("s"))]))
        .with("descending", many(vec![boolean(true), boolean(false)]));
    let refused = step("LazyFrame.sort", sample(), &given)
        .err()
        .expect("a list of another length");
    assert_eq!(
        wrong(&refused),
        (
            "descending",
            "a Boolean, or a list of Booleans, one for each sort key",
            "a list of another length"
        )
    );
}

#[test]
fn a_slice_of_an_array_that_polars_cannot_slice_is_refused_in_polars_words_at_the_call() {
    for (entry, given, said) in [
        (
            "Expr.arr.slice",
            Arguments::new()
                .with("offset", Argument::Expression(lit(1.5_f64)))
                .with("length", Argument::Expression(lit(2_i64)))
                .with("as_array", boolean(true)),
            "Offset must be a constant `i64` value if `as_array=true`, got: dyn float: 1.5",
        ),
        (
            "Expr.arr.slice",
            Arguments::new()
                .with("offset", Argument::Expression(lit(0_i64)))
                .with("length", Argument::Expression(lit(1.5_f64)))
                .with("as_array", boolean(true)),
            "Length must be a constant `i64` value if `as_array=true`, got: dyn float: 1.5",
        ),
        (
            "Expr.arr.head",
            Arguments::new()
                .with("n", Argument::Expression(lit(1.5_f64)))
                .with("as_array", boolean(true)),
            "Length must be a constant `i64` value if `as_array=true`, got: dyn float: 1.5",
        ),
    ] {
        let refused = method(entry, col("a"), &given).expect_err("a float as a count");
        let (source, words) = polars_error(&refused);
        assert!(
            matches!(source, polars::prelude::PolarsError::InvalidOperation(_)),
            "{entry}: {source:?}"
        );
        assert_eq!(words, said, "{entry}");
    }
}

#[test]
fn an_offset_that_is_no_literal_where_as_array_is_set_is_refused_at_the_offset() {
    let given = Arguments::new()
        .with("offset", Argument::Expression(col("x")))
        .with("length", Argument::Expression(lit(2_i64)))
        .with("as_array", boolean(true));
    let refused = method("Expr.arr.slice", col("a"), &given).expect_err("a column");
    assert_eq!(
        wrong(&refused),
        (
            "offset",
            "an integer literal where `as_array=True`",
            "an expression"
        )
    );
}
