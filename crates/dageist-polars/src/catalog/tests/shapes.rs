//! `reshape`, built through the catalogue and run on small tables. The expected values are what
//! Python Polars 2.2.0 gives of the same table, recorded here by hand: each test says which call.

use polars::prelude::{DataFrame, DataType, IntoLazy, NamedFrom, Series, col, df};

use crate::catalog::{Argument, Arguments};

use super::build::{many, method, run};

/// The column of `frame` that `reshape` given `dimensions` makes of the column `a`.
fn reshaped(frame: DataFrame, dimensions: &[i64]) -> Series {
    let arguments = Arguments::new().with(
        "dimensions",
        many(dimensions.iter().copied().map(Argument::Integer).collect()),
    );
    let built = method("Expr.reshape", col("a"), &arguments).unwrap();
    run(frame.lazy().select([built.alias("out")]))
        .column("out")
        .unwrap()
        .as_materialized_series()
        .clone()
}

/// The integers `rows`, cast to the array dtype `dtype`, one array for each row.
fn arrays(rows: &[&[i64]], dtype: &DataType) -> Series {
    let rows: Vec<Series> = rows
        .iter()
        .map(|row| Series::new("".into(), row.to_vec()))
        .collect();
    Series::new("out".into(), rows).cast(dtype).unwrap()
}

fn array(width: usize) -> DataType {
    DataType::Array(Box::new(DataType::Int64), width)
}

fn six() -> DataFrame {
    df!("a" => [1_i64, 2, 3, 4, 5, 6]).unwrap()
}

/// `pl.col("a").reshape((3, 2))` gives three arrays of two values, `(2, 3)` two of three, and
/// `(-1, 3)` and `(-2, 3)` infer the two, as any negative first dimension is inferred. `(1, 1, 6)`
/// gives one array of one array of six.
#[test]
fn reshape_gives_the_values_in_the_shape_of_its_dimensions() {
    let pairs = arrays(&[&[1, 2], &[3, 4], &[5, 6]], &array(2));
    assert!(reshaped(six(), &[3, 2]).equals(&pairs));
    let threes = arrays(&[&[1, 2, 3], &[4, 5, 6]], &array(3));
    for dimensions in [[2, 3], [-1, 3], [-2, 3]] {
        assert!(
            reshaped(six(), &dimensions).equals(&threes),
            "{dimensions:?}"
        );
    }
    let nested = reshaped(six(), &[1, 1, 6]);
    assert_eq!(nested.dtype(), &DataType::Array(Box::new(array(6)), 1));
    assert_eq!(nested.len(), 1);
}

/// `pl.col("a").reshape((-1,))` of a column of lists gives their elements, which a null or an empty
/// list gives none of, and of a column that is no list or array gives the column.
#[test]
fn reshape_to_one_dimension_gives_the_values_inside_the_lists() {
    let lists = DataFrame::new(
        4,
        vec![
            Series::new(
                "a".into(),
                [
                    Some(Series::new("".into(), [1_i64, 2])),
                    Some(Series::new("".into(), [3_i64])),
                    None,
                    Some(Series::new("".into(), Vec::<i64>::new())),
                ],
            )
            .into(),
        ],
    )
    .unwrap();
    assert!(reshaped(lists, &[-1]).equals(&Series::new("out".into(), [1_i64, 2, 3])));
    let values = Series::new("out".into(), [1_i64, 2, 3, 4, 5, 6]);
    assert!(reshaped(six(), &[-1]).equals(&values));
    assert!(reshaped(six(), &[6]).equals(&values));
}

/// A zero dimension is Polars' to take of no values: `pl.col("a").reshape((3, 0))` of an empty
/// column gives three empty arrays.
#[test]
fn reshape_of_no_values_gives_the_rows_of_its_first_dimension() {
    let empty = six().clear();
    let out = reshaped(empty, &[3, 0]);
    assert_eq!(out.len(), 3);
    assert_eq!(out.dtype(), &array(0));
}
