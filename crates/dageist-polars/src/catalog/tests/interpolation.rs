//! `interpolate`, `interpolate_by` and the step `interpolate`, built through the catalogue and run
//! on small tables. The expected values are worked out by hand, each as Python Polars 2.2.0 gives
//! it.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, col, df};

use crate::catalog::{Argument, Arguments};

use super::build::{method, no_arguments, run, step};

/// The floats of the column `name` of `frame`.
fn floats(frame: &DataFrame, name: &str) -> Vec<Option<f64>> {
    frame
        .column(name)
        .expect("a column")
        .f64()
        .expect("floats")
        .iter()
        .collect()
}

fn selected(frame: &DataFrame, expression: Expr) -> DataFrame {
    run(frame.clone().lazy().select([expression.alias("out")]))
}

fn choosing(word: &str) -> Arguments {
    Arguments::new().with("method", Argument::Choice(word.to_owned()))
}

/// The values: one null before the first value, two between the two and one after the last.
fn gaps() -> DataFrame {
    df!("x" => [None, Some(1_i64), None, None, Some(8), None]).expect("a table")
}

/// The linear method, the default, puts the two nulls between 1 and 8 at equal steps, `1 + 7/3`
/// and `1 + 14/3`, as floats. The nearest method gives each the nearer of 1 and 8 and keeps the
/// integers. The nulls before the first value and after the last stay.
#[test]
fn interpolate_fills_between_values_by_each_method() {
    let linear = [
        None,
        Some(1.0),
        Some(1.0 + 7.0 / 3.0),
        Some(1.0 + 14.0 / 3.0),
        Some(8.0),
        None,
    ];
    for arguments in [no_arguments(), choosing("linear")] {
        let expression = method("Expr.interpolate", col("x"), &arguments).expect("it builds");
        assert_eq!(floats(&selected(&gaps(), expression), "out"), linear);
    }
    let expression = method("Expr.interpolate", col("x"), &choosing("nearest")).expect("it builds");
    let out = selected(&gaps(), expression);
    assert_eq!(
        out.column("out").expect("a column").dtype(),
        &DataType::Int64
    );
    assert_eq!(
        super::build::integers(&out, "out"),
        [None, Some(1), Some(1), Some(8), Some(8), None]
    );
}

/// The key 1, 2, 3, 8, 9: the values at the keys 2 and 3 between 1 at key 1 and 8 at key 8 are 2
/// and 3, and not the equal steps of `interpolate`.
#[test]
fn interpolate_by_fills_by_the_distance_in_the_key() {
    let frame = df!(
        "x" => [Some(1_i64), None, None, Some(8), None],
        "k" => [1_i64, 2, 3, 8, 9],
    )
    .expect("a table");
    let arguments = Arguments::new().with("by", Argument::Expression(col("k")));
    let expression = method("Expr.interpolate_by", col("x"), &arguments).expect("it builds");
    assert_eq!(
        floats(&selected(&frame, expression), "out"),
        [Some(1.0), Some(2.0), Some(3.0), Some(8.0), None]
    );
}

/// The step interpolates every column by the linear method: an integer column becomes floats, a
/// float column stays one, and a string column is left as it is. A table of no columns keeps its
/// height.
#[test]
fn the_step_interpolates_every_column_and_keeps_the_height_of_a_table_of_none() {
    let frame = df!(
        "a" => [Some(1_i64), None, Some(3)],
        "b" => [Some(1.0_f64), None, Some(2.0)],
        "s" => [Some("x"), None, Some("z")],
    )
    .expect("a table");
    let out = run(step(
        "LazyFrame.interpolate",
        frame.clone().lazy(),
        &no_arguments(),
    )
    .expect("it builds"));
    assert_eq!(floats(&out, "a"), [Some(1.0), Some(2.0), Some(3.0)]);
    assert_eq!(floats(&out, "b"), [Some(1.0), Some(1.5), Some(2.0)]);
    assert_eq!(out.column("s").expect("a column").null_count(), 1);
    let none = frame
        .select(Vec::<polars::prelude::PlSmallStr>::new())
        .expect("no columns");
    let out = run(step("LazyFrame.interpolate", none.lazy(), &no_arguments()).expect("it builds"));
    assert_eq!((out.height(), out.width()), (3, 0));
}
