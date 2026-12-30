//! `cumulative_eval`, built through the catalogue and executed on a table of four rows. The
//! expected values are written here by hand from what Python Polars 2.2.0 documents of it: the
//! body runs on each prefix of the values, on the prefixes that hold `min_samples` values that are
//! not null, and reads the value of the last row of the prefix of a column.

use polars::prelude::{DataFrame, Expr, IntoLazy, NamedFrom, Series, col, element};

use crate::catalog::{Argument, Arguments};

use super::build::{expression_arg, method, run};

/// The column `v`, which begins with a null, and the column `n`.
fn table() -> DataFrame {
    let v = Series::new("v".into(), [None, Some(2_i64), Some(3), Some(4)]);
    let n = Series::new("n".into(), [10_i64, 20, 30, 40]);
    DataFrame::new(4, vec![v.into(), n.into()]).unwrap()
}

/// What `cumulative_eval` gives of `body` after `v`, with `min_samples` where it is given.
fn accumulated(body: Expr, min_samples: Option<i64>) -> Vec<Option<i64>> {
    let mut arguments = Arguments::new().with("expr", expression_arg(body));
    if let Some(samples) = min_samples {
        arguments = arguments.with("min_samples", Argument::Integer(samples));
    }
    let built = method("Expr.cumulative_eval", col("v"), &arguments).unwrap();
    let frame = run(table().lazy().select([built.alias("out")]));
    let out = frame.column("out").unwrap().i64().unwrap();
    out.iter().collect()
}

#[test]
fn cumulative_eval_runs_its_body_on_each_prefix_that_holds_min_samples_values() {
    // The prefixes of `v` are [null], [null, 2], [null, 2, 3] and [null, 2, 3, 4], which hold 0,
    // 1, 2 and 3 values that are not null. The sum of each is 0, 2, 5 and 9.
    let summed = || element().sum();
    // Not given, `min_samples` is 1: the first prefix gives null.
    assert_eq!(
        accumulated(summed(), None),
        [None, Some(2), Some(5), Some(9)]
    );
    // At 0 the body runs on each prefix, and the sum of no value is 0.
    assert_eq!(
        accumulated(summed(), Some(0)),
        [Some(0), Some(2), Some(5), Some(9)]
    );
    // At 2 the first two prefixes give null.
    assert_eq!(
        accumulated(summed(), Some(2)),
        [None, None, Some(5), Some(9)]
    );
}

#[test]
fn a_column_in_a_body_of_cumulative_eval_is_the_value_of_the_last_row_of_the_prefix() {
    // The last rows of the prefixes hold 10, 20, 30 and 40 of `n`, added to the sums 0, 2, 5 and
    // 9. The first prefix gives null, as above.
    assert_eq!(
        accumulated(element().sum() + col("n"), None),
        [None, Some(22), Some(35), Some(49)]
    );
}
