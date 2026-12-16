//! The methods that parse a string as a `Date`, a `Datetime`, a `Time`, a `Decimal` and an
//! integer, built through the catalogue and executed on small tables, against the values and the
//! dtypes Python Polars 2.2.0 gives them, which are written here by hand.

use polars::prelude::{DataFrame, DataType, IntoLazy, TimeUnit, TimeZone, col, df, lit};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, dtype_of, method, run, string};

fn dtype(value: DataType) -> Argument {
    Argument::Dtype(value)
}

/// Strings that hold a date, a time, a `Datetime` and fractional seconds, with a null among them.
fn string_frame() -> DataFrame {
    df!("t" => [Some("2020-01-31"), None, Some("1999-12-01")]).expect("a table")
}

fn dates_of(frame: &DataFrame) -> Vec<Option<i32>> {
    frame
        .column("out")
        .expect("a column")
        .date()
        .expect("dates")
        .phys
        .iter()
        .collect()
}

#[test]
fn a_date_is_the_days_since_the_epoch_of_what_the_format_reads_and_a_null_stays_one() {
    let given = Arguments::new().with("format", string("%Y-%m-%d"));
    let expr = method("Expr.str.to_date", col("t"), &given).unwrap();
    let out = run(string_frame().lazy().select([expr.alias("out")]));
    assert_eq!(dates_of(&out), [Some(18_292), None, Some(10_926)]);
}

#[test]
fn strptime_of_each_dtype_it_makes_is_the_method_that_dtype_names() {
    let format = || Arguments::new().with("format", string("%Y-%m-%d"));
    // A date.
    let by_dtype = method(
        "Expr.str.strptime",
        col("t"),
        &format().with("dtype", dtype(DataType::Date)),
    )
    .unwrap();
    let by_method = method("Expr.str.to_date", col("t"), &format()).unwrap();
    assert_eq!(
        dates_of(&run(string_frame().lazy().select([by_dtype.alias("out")]))),
        dates_of(&run(string_frame().lazy().select([by_method.alias("out")])))
    );
    // A `Datetime`, in the time unit and the time zone of the dtype.
    let datetime = DataType::Datetime(
        TimeUnit::Milliseconds,
        TimeZone::opt_try_new(Some("UTC")).unwrap(),
    );
    let by_dtype = method(
        "Expr.str.strptime",
        col("s"),
        &format().with("dtype", dtype(datetime.clone())),
    )
    .unwrap();
    assert_eq!(dtype_of(&by_dtype), datetime);
    let by_method = method(
        "Expr.str.to_datetime",
        col("s"),
        &format()
            .with("time_unit", Argument::Choice("ms".into()))
            .with("time_zone", Argument::TimeZone(Some("UTC".to_owned()))),
    )
    .unwrap();
    assert_eq!(dtype_of(&by_method), datetime);
    // A `Time`.
    let by_dtype = method(
        "Expr.str.strptime",
        col("s"),
        &Arguments::new().with("dtype", dtype(DataType::Time)),
    )
    .unwrap();
    assert_eq!(dtype_of(&by_dtype), DataType::Time);
}

#[test]
fn strptime_of_a_dtype_that_is_none_of_the_three_is_refused_in_python_words() {
    for refused in [DataType::Int64, DataType::String, DataType::Boolean] {
        let error = method(
            "Expr.str.strptime",
            col("s"),
            &Arguments::new().with("dtype", dtype(refused.clone())),
        )
        .expect_err(&refused.to_string());
        assert!(
            matches!(&error, BuildError::OutOfRange { parameter, expected }
                if parameter == "dtype" && expected == "`dtype` must be of type {Date, Datetime, Time}"),
            "{refused}: {error}"
        );
    }
}

#[test]
fn a_datetime_is_in_the_unit_its_fraction_sets_and_in_utc_where_its_format_holds_an_offset() {
    let of = |format: &str| {
        let expr = method(
            "Expr.str.to_datetime",
            col("s"),
            &Arguments::new().with("format", string(format)),
        )
        .unwrap();
        dtype_of(&expr)
    };
    let utc = TimeZone::opt_try_new(Some("UTC")).unwrap();
    assert_eq!(
        of("%Y-%m-%d %H:%M:%S"),
        DataType::Datetime(TimeUnit::Microseconds, None)
    );
    assert_eq!(
        of("%Y-%m-%d %H:%M:%S%.3f"),
        DataType::Datetime(TimeUnit::Milliseconds, None)
    );
    assert_eq!(
        of("%Y-%m-%d %H:%M:%S%.9f"),
        DataType::Datetime(TimeUnit::Nanoseconds, None)
    );
    assert_eq!(
        of("%Y-%m-%d %H:%M:%S%z"),
        DataType::Datetime(TimeUnit::Microseconds, utc)
    );
}

#[test]
fn a_decimal_has_38_digits_and_the_scale_given_and_a_negative_scale_is_refused() {
    let scaled = |scale: i64| {
        method(
            "Expr.str.to_decimal",
            col("s"),
            &Arguments::new().with("scale", Argument::Integer(scale)),
        )
    };
    let made = scaled(2).unwrap();
    assert!(
        matches!(dtype_of(&made), DataType::Decimal(38, 2)),
        "{:?}",
        dtype_of(&made)
    );
    assert!(matches!(
        scaled(-1),
        Err(BuildError::OutOfRange { ref parameter, .. }) if parameter == "scale"
    ));
}

#[test]
fn an_integer_is_read_in_the_base_given_as_the_dtype_given() {
    let numbers = df!("t" => ["ff", "10", "z"]).expect("a table");
    let read = |arguments: Arguments| {
        let expr = method("Expr.str.to_integer", col("t"), &arguments).unwrap();
        let out = run(numbers.clone().lazy().select([expr.alias("out")]));
        out.column("out")
            .expect("a column")
            .cast(&DataType::Int64)
            .expect("a cast")
            .i64()
            .expect("integers")
            .iter()
            .collect::<Vec<_>>()
    };
    let lenient = Arguments::new()
        .with("base", Argument::Expression(lit(16)))
        .with("strict", boolean(false));
    assert_eq!(read(lenient), [Some(255), Some(16), None]);
    let defaults = method("Expr.str.to_integer", col("s"), &Arguments::new()).unwrap();
    assert_eq!(dtype_of(&defaults), DataType::Int64);
    let narrow = method(
        "Expr.str.to_integer",
        col("s"),
        &Arguments::new().with("dtype", dtype(DataType::Int8)),
    )
    .unwrap();
    assert_eq!(dtype_of(&narrow), DataType::Int8);
}
