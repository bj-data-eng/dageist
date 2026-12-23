//! The ranges built through the catalogue and executed on small tables, against the values that
//! Python Polars documents for them, derived here by hand.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, TimeUnit, df, lit};

use crate::catalog::{Argument, Arguments};

use super::build::{expression_arg, function, run};

/// The values `expr` gives, as integers, and their dtype, where it is selected from one row.
fn integers_of(expr: Expr) -> (DataType, Vec<Option<i64>>) {
    let table: DataFrame = df!("row" => [0_i64]).expect("a table");
    let out = run(table.lazy().select([expr.alias("out")]));
    let column = out.column("out").expect("a column");
    let values = column
        .cast(&DataType::Int64)
        .expect("integers")
        .i64()
        .expect("integers")
        .iter()
        .collect();
    (column.dtype().clone(), values)
}

/// `id` from `start` to `end` by `interval`.
fn range(id: &str, start: Expr, end: Expr, interval: &str) -> (DataType, Vec<Option<i64>>) {
    let arguments = Arguments::new()
        .with("start", expression_arg(start))
        .with("end", expression_arg(end))
        .with("interval", Argument::Duration(interval.to_owned()));
    integers_of(function(id, &arguments).expect("the range builds"))
}

#[test]
fn the_interval_of_a_temporal_range_is_read_as_python_reads_it() {
    let naive = DataType::Datetime(TimeUnit::Microseconds, None);
    let at = |microseconds: i64| lit(microseconds).cast(naive.clone());
    // Python removes the spaces and lowercases `1 D` to `1d`: three days, a day apart.
    let (dtype, values) = range("polars.datetime_range", at(0), at(172_800_000_000), " 1 D");
    assert_eq!(dtype, naive);
    assert_eq!(
        values,
        [Some(0), Some(86_400_000_000), Some(172_800_000_000)]
    );
    // `1NS` is `1ns`, and Python gives a range whose interval says `ns` the time unit `ns`: a
    // microsecond holds 1,000 nanoseconds, and both ends.
    let (dtype, values) = range("polars.datetime_range", at(0), at(1), "1NS");
    assert_eq!(dtype, DataType::Datetime(TimeUnit::Nanoseconds, None));
    assert_eq!(values.len(), 1_001);
    assert_eq!(values[1], Some(1));
    // Two hours, an hour apart, in nanoseconds since midnight.
    let time = |nanoseconds: i64| lit(nanoseconds).cast(DataType::Time);
    let (dtype, values) = range("polars.time_range", time(0), time(7_200_000_000_000), "1 H");
    assert_eq!(dtype, DataType::Time);
    assert_eq!(
        values,
        [Some(0), Some(3_600_000_000_000), Some(7_200_000_000_000)]
    );
    let dates = |days: i32| lit(days).cast(DataType::Date);
    let (dtype, values) = range("polars.date_range", dates(0), dates(14), "1W");
    assert_eq!(dtype, DataType::Date);
    assert_eq!(values, [Some(0), Some(7), Some(14)]);
}
