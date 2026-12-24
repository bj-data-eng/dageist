//! `reshape` and `hist`, built through the catalogue and run on small tables. The expected values
//! are what Python Polars 2.2.0 gives of the same table, recorded here by hand: each test says
//! which call.

use polars::prelude::{DataFrame, DataType, IntoLazy, NamedFrom, Series, col, df};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, expression_arg, many, method, run};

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

/// Seven values, `a`, and edges as a column, `e`.
fn counted() -> DataFrame {
    df!(
        "a" => [1_i64, 3, 8, 8, 2, 1, 3],
        "e" => [1_i64, 2, 3, 9, 10, 11, 12],
    )
    .unwrap()
}

/// What `hist` of the column `a`, given `arguments`, gives.
fn binned(arguments: Vec<(&'static str, Argument)>) -> Series {
    let arguments = arguments
        .into_iter()
        .fold(Arguments::new(), |all, (name, argument)| {
            all.with(name, argument)
        });
    let built = method("Expr.hist", col("a"), &arguments).unwrap();
    run(counted().lazy().select([built.alias("out")]))
        .column("out")
        .unwrap()
        .as_materialized_series()
        .clone()
}

fn counts(series: &Series) -> Vec<Option<u32>> {
    series.u32().unwrap().iter().collect()
}

/// `pl.col("a").hist()` makes ten bins from the least value, 1, to the greatest, 8, and counts
/// `[2, 1, 2, 0, 0, 0, 0, 0, 0, 2]`. `hist(bins=[1, 2, 3])` counts the values from 1 to 2 and above
/// 2 to 3, `[3, 2]`, as `hist(bins=[1.0, 2.0, 3.0])` does and `hist(bins=pl.col("e").head(3))`,
/// whose values are those edges. `bins=[]` and `bins=[2]` make no bin.
#[test]
fn hist_counts_the_values_between_each_two_edges_of_bins() {
    let ten: Vec<Option<u32>> = [2, 1, 2, 0, 0, 0, 0, 0, 0, 2].map(Some).to_vec();
    assert_eq!(counts(&binned(vec![])), ten);
    let two = vec![Some(3), Some(2)];
    let integers = many([1, 2, 3].map(Argument::Integer).to_vec());
    assert_eq!(counts(&binned(vec![("bins", integers)])), two);
    let floats = many([1.0, 2.0, 3.0].map(Argument::Float).to_vec());
    assert_eq!(counts(&binned(vec![("bins", floats)])), two);
    let column = expression_arg(col("e").head(Some(3)));
    assert_eq!(counts(&binned(vec![("bins", column)])), two);
    for none in [Vec::new(), vec![Argument::Integer(2)]] {
        assert_eq!(binned(vec![("bins", many(none))]).len(), 0);
    }
}

/// `pl.col("a").hist(bin_count=3, include_breakpoint=True, include_category=True)` gives the
/// struct of each bin's upper edge, its interval and its count: the edges are `1 + 7k/3`, and the
/// first interval is closed on the left. `include_breakpoint` or `include_category` alone gives the
/// struct of that field and the count.
#[test]
fn hist_gives_the_fields_that_its_options_ask_for() {
    let three = ("bin_count", Argument::Integer(3));
    assert_eq!(
        counts(&binned(vec![three.clone()])),
        vec![Some(5), Some(0), Some(2)]
    );
    let both = binned(vec![
        three.clone(),
        ("include_breakpoint", boolean(true)),
        ("include_category", boolean(true)),
    ]);
    let fields = both.struct_().unwrap().fields_as_series();
    let names: Vec<&str> = fields.iter().map(|field| field.name().as_str()).collect();
    assert_eq!(names, ["breakpoint", "category", "count"]);
    let breakpoints: Vec<Option<f64>> = fields[0].f64().unwrap().iter().collect();
    assert_eq!(
        breakpoints,
        [1.0 + 7.0 / 3.0, 1.0 + 2.0 * 7.0 / 3.0, 8.0].map(Some)
    );
    let categories = fields[1].cast(&DataType::String).unwrap();
    let categories: Vec<Option<&str>> = categories.str().unwrap().iter().collect();
    assert_eq!(
        categories,
        ["[1.0, 3.333333]", "(3.333333, 5.666667]", "(5.666667, 8.0]"].map(Some)
    );
    assert_eq!(counts(&fields[2]), [5, 0, 2].map(Some).to_vec());
    for (option, field) in [
        ("include_breakpoint", "breakpoint"),
        ("include_category", "category"),
    ] {
        let one = binned(vec![three.clone(), (option, boolean(true))]);
        let fields = one.struct_().unwrap().fields_as_series();
        let names: Vec<&str> = fields.iter().map(|field| field.name().as_str()).collect();
        assert_eq!(names, [field, "count"]);
    }
}
