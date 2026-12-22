//! Candidates for a slot against Polars' documented behavior: a literal without
//! an explicit dtype takes the dtype Polars gives it, and a candidate fits where
//! the tables allow that dtype.

use dageist_polars::polars_types::polars_example_dtype;

use super::local::{fit, literal_class};

use polars::prelude::{DataType, IntoLazy, lit};

use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, ArgumentSlot, Candidate, InsertionPoint, Literal, Slot};
use dageist_polars::polars_types::from_polars_dtype;

fn entry(id: &str) -> &'static dageist_catalog::Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("no entry {id}"))
}

fn after(dtype: Representative) -> After {
    After::Value {
        dtype,
        result_length: ResultLength::FrameLength,
    }
}

fn select() -> Context {
    Context::step(Outer::Select)
}

/// The slot of the argument `parameter` of `id` after a value of `receiver`, in a select.
fn argument(id: &str, parameter: &'static str, receiver: Representative) -> Slot<'static> {
    let insertion_point = InsertionPoint::new(select(), after(receiver));
    Slot::new(
        None,
        Some(ArgumentSlot::new(entry(id), parameter, insertion_point)),
    )
    .expect("a slot")
}

/// The dtype Polars gives `expression` selected from a table with no rows.
fn polars_dtype(expression: polars::prelude::Expr) -> DataType {
    let schema = polars::prelude::DataFrame::empty()
        .lazy()
        .select([expression])
        .collect_schema()
        .expect("Polars resolves a literal");
    schema.iter().next().expect("one column").1.clone()
}

#[test]
fn a_literal_without_an_explicit_dtype_has_the_dtype_polars_gives_it() {
    // An integer literal is the narrowest integer dtype it fits, a float literal a float, and a
    // string literal a String.
    let cases = [
        (Literal::Integer(1), lit(1_i64)),
        (Literal::Integer(3_000_000_000), lit(3_000_000_000_i64)),
        (Literal::Float(1.5), lit(1.5_f64)),
        (Literal::String("x".to_owned()), lit("x")),
    ];
    for (literal, expression) in cases {
        let expected =
            Representative::of(&from_polars_dtype(&polars_dtype(expression))).expect("a class");
        assert_eq!(literal_class(&literal), Some(expected), "{literal:?}");
    }
    // By hand, from what Polars documents of a numeric literal without an explicit dtype.
    assert_eq!(
        literal_class(&Literal::Integer(1)),
        Some(Representative::Int32)
    );
    assert_eq!(
        literal_class(&Literal::Integer(3_000_000_000)),
        Some(Representative::Int64)
    );
    assert_eq!(
        literal_class(&Literal::Float(1.5)),
        Some(Representative::Float64)
    );
}

#[test]
fn a_numeric_literal_that_fits_the_receiver_gives_the_dtype_polars_gives_the_call() {
    // `u8 - 1` is a `UInt8` and `f32 - 1` a `Float32`: the literal adapts to the column, where the
    // tables, measured with a column of its own dtype, would say `Int32` and `Float64`. A float
    // literal beside integers makes a `Float64`.
    let cases = [
        (
            Representative::UInt8,
            Literal::Integer(1),
            lit(1_i64),
            DataType::UInt8,
        ),
        (
            Representative::Float32,
            Literal::Integer(1),
            lit(1_i64),
            DataType::Float32,
        ),
        (
            Representative::Float32,
            Literal::Float(1.5),
            lit(1.5_f64),
            DataType::Float32,
        ),
        (
            Representative::Int8,
            Literal::Float(1.5),
            lit(1.5_f64),
            DataType::Float64,
        ),
    ];
    for (receiver, literal, number, polars) in cases {
        let slot = argument("Expr.sub", "other", receiver);
        let found = fit(&Candidate::Literal(literal.clone()), &slot).expect("a class");
        assert!(
            found.verdict().is_allowed(),
            "{literal:?} after {receiver}: {found:?}"
        );
        let said = found
            .verdict()
            .allowance()
            .and_then(|allowance| allowance.result())
            .and_then(|result| result.class());
        let column = polars_dtype_after(receiver, |column| column - number.clone());
        assert_eq!(column, polars, "what Polars gives");
        assert_eq!(
            said,
            Representative::of(&from_polars_dtype(&polars)),
            "{literal:?} after {receiver}"
        );
    }
}

#[test]
fn a_numeric_literal_that_does_not_fit_the_receiver_leaves_what_arithmetic_gives_not_known() {
    // Polars widens the column: `u8 - 300` is a `UInt16`, which is not what the tables say of
    // either dtype the literal could take.
    let slot = argument("Expr.sub", "other", Representative::UInt8);
    let found = fit(&Candidate::Literal(Literal::Integer(300)), &slot).expect("a class");
    assert!(found.verdict().is_allowed(), "{found:?}");
    let said = found
        .verdict()
        .allowance()
        .and_then(|allowance| allowance.result());
    assert!(said.is_none(), "{said:?}");
    assert_eq!(
        polars_dtype_after(Representative::UInt8, |column| column - lit(300_i64)),
        DataType::UInt16
    );
}

/// The dtype Polars gives `build` of a column of `receiver`.
fn polars_dtype_after(
    receiver: Representative,
    build: impl FnOnce(polars::prelude::Expr) -> polars::prelude::Expr,
) -> DataType {
    use polars::prelude::{DataFrame, Field, Schema, col};
    let schema = Schema::from_iter([Field::new("a".into(), polars_example_dtype(receiver))]);
    let schema = DataFrame::empty_with_schema(&schema)
        .lazy()
        .select([build(col("a"))])
        .collect_schema()
        .expect("Polars resolves it");
    schema.iter().next().expect("one column").1.clone()
}
