//! The methods of the `cat` namespace built through the catalogue and executed on small tables,
//! against values worked out by hand from the strings and the codes, which Python Polars 2.2.0
//! gives too.

use polars::prelude::{
    Categories, DataFrame, DataType, FrozenCategories, IntoLazy, NamedFrom, PolarsResult, Series,
    col,
};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, method, no_arguments, string};

fn categorical() -> DataType {
    DataType::from_categories(Categories::global())
}

fn enumeration(categories: [&str; 2]) -> DataType {
    DataType::from_frozen_categories(
        FrozenCategories::new(categories).expect("categories that differ"),
    )
}

/// A `Categorical` column `c`, an `Enum` column `e` of `a` and `b`, the codes `n` and the floats
/// `f`.
fn table() -> DataFrame {
    crate::startup::ensure();
    let columns = [
        Series::new("c".into(), [Some("Café"), Some("345"), Some("東京"), None])
            .cast(&categorical())
            .expect("a `Categorical`"),
        Series::new("e".into(), [Some("b"), Some("a"), None, Some("b")])
            .cast(&enumeration(["a", "b"]))
            .expect("an `Enum`"),
        Series::new("n".into(), [Some(1_i64), Some(0), Some(5), None]),
        Series::new("f".into(), [1.9_f64, 0.0, -0.5, 1.0]),
    ];
    DataFrame::new(4, columns.map(Into::into).to_vec()).expect("a table")
}

fn given(parameters: &[(&'static str, Argument)]) -> Arguments {
    parameters
        .iter()
        .fold(Arguments::new(), |arguments, (name, argument)| {
            arguments.with(name, argument.clone())
        })
}

fn of(name: &str, id: &str, arguments: &Arguments) -> PolarsResult<Series> {
    let expr = method(id, col(name), arguments).expect("the method builds");
    let out = table().lazy().select([expr.alias("out")]).collect()?;
    Ok(out.column("out")?.as_materialized_series().clone())
}

fn strings(column: &Series) -> Vec<Option<String>> {
    let strings = column.cast(&DataType::String).expect("strings");
    strings
        .str()
        .expect("strings")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn owned(values: [Option<&str>; 4]) -> Vec<Option<String>> {
    values.map(|value| value.map(str::to_owned)).to_vec()
}

/// `Café` is 5 bytes and 4 characters, `345` 3 and 3, `東京` 6 and 2.
#[test]
fn the_lengths_count_the_bytes_and_the_characters_of_each_category() {
    let lengths = |id| {
        of("c", id, &no_arguments())
            .expect("Polars runs the method")
            .u32()
            .expect("`UInt32` lengths")
            .iter()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lengths("Expr.cat.len_bytes"),
        [Some(5), Some(3), Some(6), None]
    );
    assert_eq!(
        lengths("Expr.cat.len_chars"),
        [Some(4), Some(3), Some(2), None]
    );
}

#[test]
fn a_category_is_tested_for_the_string_it_starts_or_ends_with() {
    let tested = |id, parameter, sought| {
        of("c", id, &given(&[(parameter, string(sought))]))
            .expect("Polars runs the method")
            .bool()
            .expect("Booleans")
            .iter()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        tested("Expr.cat.starts_with", "prefix", "Ca"),
        [Some(true), Some(false), Some(false), None]
    );
    assert_eq!(
        tested("Expr.cat.ends_with", "suffix", "5"),
        [Some(false), Some(true), Some(false), None]
    );
}

/// The characters from index 1, two of them, and the last two where no `length` is given.
#[test]
fn a_slice_is_a_string_of_characters_of_each_category() {
    let slice = |parameters: &[(&'static str, Argument)]| {
        let column = of("c", "Expr.cat.slice", &given(parameters)).expect("Polars slices");
        assert_eq!(*column.dtype(), DataType::String);
        strings(&column)
    };
    assert_eq!(
        slice(&[
            ("offset", Argument::Integer(1)),
            ("length", Argument::Integer(2))
        ]),
        owned([Some("af"), Some("45"), Some("京"), None])
    );
    assert_eq!(
        slice(&[("offset", Argument::Integer(-2))]),
        owned([Some("fé"), Some("45"), Some("東京"), None])
    );
    assert!(
        method(
            "Expr.cat.slice",
            col("c"),
            &given(&[
                ("offset", Argument::Integer(0)),
                ("length", Argument::Integer(-1))
            ])
        )
        .is_err()
    );
}

/// The codes of `b`, `a` and `b` in the categories `a` and `b`, as a `UInt8`.
#[test]
fn physical_gives_the_code_of_each_value() {
    let codes = of("e", "Expr.cat.physical", &no_arguments()).expect("Polars runs the method");
    assert_eq!(*codes.dtype(), DataType::UInt8);
    assert_eq!(
        codes.u8().expect("codes").iter().collect::<Vec<_>>(),
        [Some(1), Some(0), None, Some(1)]
    );
}

/// The codes 1, 0 and 5 of the categories `x` and `y`: 5 is of no category, which `strict`, the
/// default, refuses and without it is a null. A float is truncated to its code.
#[test]
fn to_reads_codes_as_categories_and_strict_refuses_a_code_of_none() {
    let dtype = || ("dtype", Argument::Dtype(enumeration(["x", "y"])));
    let lenient = [dtype(), ("strict", boolean(false))];
    let column = of("n", "Expr.cat.to", &given(&lenient)).expect("Polars casts");
    assert_eq!(*column.dtype(), enumeration(["x", "y"]));
    assert_eq!(strings(&column), owned([Some("y"), Some("x"), None, None]));
    let error = of("n", "Expr.cat.to", &given(&[dtype()])).expect_err("a code of no category");
    assert!(
        error.to_string().contains("invalid category value"),
        "{error}"
    );
    assert_eq!(
        strings(&of("f", "Expr.cat.to", &given(&[dtype()])).expect("codes of floats")),
        owned([Some("y"), Some("x"), Some("x"), Some("y")])
    );
}
