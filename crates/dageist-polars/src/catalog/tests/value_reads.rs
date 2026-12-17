//! The five methods that ask whether the values are in order, read one, shorten them to runs, give
//! the values as they are stored or reverse each array, built through the catalogue and run on
//! small tables. The expected values are written here by hand, each as Python Polars 2.2.0 gives it.

use polars::prelude::{
    DataFrame, DataType, Expr, IntoLazy, IntoSeries, ListChunked, NamedFrom, Series, TimeUnit, col,
    df, lit,
};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, expression_arg, method, no_arguments, run};

/// The frame `frame` selected through `expression`, as the column `out`.
fn selected(frame: &DataFrame, expression: Expr) -> Series {
    run(frame.clone().lazy().select([expression.alias("out")]))
        .column("out")
        .expect("a column")
        .as_materialized_series()
        .clone()
}

/// Whether the one column of `frame` is in order, as `is_sorted` is given `arguments`.
fn sorted(frame: &DataFrame, arguments: &Arguments) -> Option<bool> {
    let said = selected(
        frame,
        method("Expr.is_sorted", col("x"), arguments).expect("the method builds"),
    );
    assert_eq!(said.len(), 1, "one value");
    said.bool().expect("a flag").get(0)
}

fn given(name: &'static str, argument: Argument) -> Arguments {
    Arguments::new().with(name, argument)
}

/// A Boolean as a document holds it where it is `None`.
fn unset() -> Argument {
    Argument::Boolean(None)
}

/// `descending` and `nulls_last` are passed on as Python passes them: absent is `False`, none asks
/// whether the values are in order under either setting, and true and false ask for one. Each of the
/// three answers differently over the same frames, as Python Polars 2.2.0 gives:
///
/// | `descending` | `[3, 2, 1]` | `[1, 2, 3]` |
/// | --- | --- | --- |
/// | absent, false | false | true |
/// | true | true | false |
/// | none | true | true |
///
/// | `nulls_last` | `[null, 1, 2]` | `[1, 2, null]` |
/// | --- | --- | --- |
/// | absent, false | true | false |
/// | true | false | true |
/// | none | true | true |
#[test]
fn is_sorted_reads_each_boolean_as_absent_true_false_and_none() {
    let falling = df!("x" => [3_i64, 2, 1]).unwrap();
    let rising = df!("x" => [1_i64, 2, 3]).unwrap();
    let nulls_first = df!("x" => [None, Some(1_i64), Some(2)]).unwrap();
    let nulls_last = df!("x" => [Some(1_i64), Some(2), None]).unwrap();
    let both = |arguments: &Arguments, first: &DataFrame, second: &DataFrame| {
        [sorted(first, arguments), sorted(second, arguments)]
    };
    let by_descending = |argument: Option<Argument>| {
        let arguments =
            argument.map_or_else(no_arguments, |argument| given("descending", argument));
        both(&arguments, &falling, &rising)
    };
    assert_eq!(by_descending(None), [Some(false), Some(true)]);
    assert_eq!(
        by_descending(Some(boolean(false))),
        [Some(false), Some(true)]
    );
    assert_eq!(
        by_descending(Some(boolean(true))),
        [Some(true), Some(false)]
    );
    assert_eq!(by_descending(Some(unset())), [Some(true), Some(true)]);
    let by_nulls_last = |argument: Option<Argument>| {
        let arguments =
            argument.map_or_else(no_arguments, |argument| given("nulls_last", argument));
        both(&arguments, &nulls_first, &nulls_last)
    };
    assert_eq!(by_nulls_last(None), [Some(true), Some(false)]);
    assert_eq!(
        by_nulls_last(Some(boolean(false))),
        [Some(true), Some(false)]
    );
    assert_eq!(
        by_nulls_last(Some(boolean(true))),
        [Some(false), Some(true)]
    );
    assert_eq!(by_nulls_last(Some(unset())), [Some(true), Some(true)]);
    // Both Booleans together: a falling run that ends in nulls.
    let falling_then_nulls = df!("x" => [Some(3_i64), Some(1), None]).unwrap();
    let both_set = Arguments::new()
        .with("descending", boolean(true))
        .with("nulls_last", boolean(true));
    assert_eq!(sorted(&falling_then_nulls, &both_set), Some(true));
    assert_eq!(sorted(&falling_then_nulls, &no_arguments()), Some(false));
    // An argument that is not a Boolean is refused as it is for any parameter.
    let wrong = given("descending", Argument::String("yes".to_owned()));
    assert!(method("Expr.is_sorted", col("x"), &wrong).is_err());
}

/// An empty column, one of one value and one of only nulls is sorted under every setting,
/// whatever the Booleans say, and gives a Boolean all the same.
#[test]
fn is_sorted_says_true_of_values_that_cannot_be_out_of_order() {
    let nothing = df!("x" => Vec::<i64>::new()).unwrap();
    let one = df!("x" => [5_i64]).unwrap();
    let nulls = df!("x" => [None::<i64>, None]).unwrap();
    for frame in [&nothing, &one, &nulls] {
        for descending in [None, Some(false), Some(true)] {
            let arguments = given("descending", Argument::Boolean(descending));
            assert_eq!(sorted(frame, &arguments), Some(true));
        }
    }
}

fn value_at(frame: &DataFrame, index: Expr, null_on_oob: Option<bool>) -> Series {
    let mut arguments = given("index", expression_arg(index));
    if let Some(set) = null_on_oob {
        arguments = arguments.with("null_on_oob", boolean(set));
    }
    selected(
        frame,
        method("Expr.get", col("x"), &arguments).expect("the method builds"),
    )
}

/// The value at an index is the one value of the column's own dtype: 20 at 1 of 10, 20, 30, 40,
/// 40 at -1, which counts from the end, 10 at -4, and a null of the same dtype out of bounds
/// where `null_on_oob` is set, at 4 and at -5. A null typed as an integer gives a null. As Python
/// Polars 2.2.0 gives.
#[test]
fn get_gives_the_value_at_an_index_and_counts_a_negative_one_from_the_end() {
    let frame = df!("x" => [10_i64, 20, 30, 40]).unwrap();
    let at = |index: i64, set: Option<bool>| {
        value_at(&frame, lit(index), set)
            .i64()
            .expect("whole numbers")
            .iter()
            .collect::<Vec<_>>()
    };
    assert_eq!(at(1, None), [Some(20)]);
    assert_eq!(at(0, None), [Some(10)]);
    assert_eq!(at(-1, None), [Some(40)]);
    assert_eq!(at(-4, None), [Some(10)]);
    assert_eq!(at(-4, Some(true)), [Some(10)]);
    assert_eq!(at(4, Some(true)), [None]);
    assert_eq!(at(-5, Some(true)), [None]);
}

/// An index out of bounds is refused at execution unless `null_on_oob` is set, with the words
/// Python Polars 2.2.0 gives, "gather indices are out of bounds", and a table of no rows has none
/// within it.
#[test]
fn get_refuses_an_index_out_of_bounds_unless_it_is_told_to_give_a_null() {
    crate::startup::ensure();
    let frame = df!("x" => [10_i64, 20, 30, 40]).unwrap();
    let nothing = frame.head(Some(0));
    let refused = |frame: &DataFrame, index: i64, set: Option<bool>| {
        let mut arguments = given("index", expression_arg(lit(index)));
        if let Some(set) = set {
            arguments = arguments.with("null_on_oob", boolean(set));
        }
        let expression = method("Expr.get", col("x"), &arguments).expect("the method builds");
        frame
            .clone()
            .lazy()
            .select([expression])
            .collect()
            .err()
            .map(|error| error.to_string())
    };
    for index in [4, -5] {
        let said = refused(&frame, index, None).expect("refused");
        assert!(said.contains("gather indices are out of bounds"), "{said}");
        assert!(refused(&frame, index, Some(false)).is_some());
        assert!(refused(&frame, index, Some(true)).is_none());
    }
    assert!(refused(&nothing, 0, None).is_some());
    assert!(refused(&nothing, 0, Some(true)).is_none());
}

/// The dtype of what `get` gives is the dtype of what it follows, whatever it is, and a null typed
/// as an integer is a null index, which gives a null.
#[test]
fn get_keeps_the_dtype_and_gives_a_null_for_a_null_index() {
    let frame = df!(
        "x" => [10_i64, 20, 30],
        "s" => ["a", "b", "c"],
    )
    .unwrap();
    let null_index = lit(polars::prelude::NULL).cast(DataType::Int64);
    let said = selected(
        &frame,
        method(
            "Expr.get",
            col("x"),
            &given("index", expression_arg(null_index)),
        )
        .expect("the method builds"),
    );
    assert_eq!(said.dtype(), &DataType::Int64);
    assert_eq!(said.i64().expect("whole numbers").get(0), None);
    let string_series = selected(
        &frame,
        method(
            "Expr.get",
            col("s"),
            &given("index", expression_arg(lit(1))),
        )
        .expect("the method builds"),
    );
    assert_eq!(string_series.dtype(), &DataType::String);
    assert_eq!(string_series.str().expect("text").get(0), Some("b"));
    // The index is the first value of another column, as an expression that is one value.
    let index = col("x").first().cast(DataType::Int64) / lit(10) - lit(1) + lit(2);
    let read = selected(
        &frame,
        method("Expr.get", col("s"), &given("index", expression_arg(index)))
            .expect("the method builds"),
    );
    assert_eq!(read.str().expect("text").get(0), Some("c"));
}

#[test]
fn get_is_given_an_index() {
    assert!(matches!(
        method("Expr.get", col("x"), &no_arguments()),
        Err(BuildError::Missing { parameter }) if parameter == "index"
    ));
}

/// Each run of equal values is a `len`, how many, as a number of 32 bits, and a `value`, in that
/// order, under the name of the column: 1, 1, 2, 2, 2, null, null, 1 are the runs 2 of 1, 3 of 2, 2
/// of null and 1 of 1, and a null equals a null. As Python Polars 2.2.0 gives, in the in-memory
/// engine.
#[test]
fn rle_gives_the_length_before_the_value_of_each_run() {
    let frame =
        df!("x" => [Some(1_i64), Some(1), Some(2), Some(2), Some(2), None, None, Some(1)]).unwrap();
    let runs = selected(
        &frame,
        method("Expr.rle", col("x"), &no_arguments()).unwrap(),
    );
    assert_eq!(
        runs.dtype(),
        &DataType::Struct(vec![
            polars::prelude::Field::new("len".into(), DataType::UInt32),
            polars::prelude::Field::new("value".into(), DataType::Int64),
        ])
    );
    let fields = runs.struct_().expect("a struct");
    let lengths: Vec<Option<u32>> = fields
        .field_by_name("len")
        .unwrap()
        .u32()
        .unwrap()
        .iter()
        .collect();
    let values: Vec<Option<i64>> = fields
        .field_by_name("value")
        .unwrap()
        .i64()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(lengths, [Some(2), Some(3), Some(2), Some(1)]);
    assert_eq!(values, [Some(1), Some(2), None, Some(1)]);
    // Strings: a, a, b, null, null.
    let words = df!("s" => [Some("a"), Some("a"), Some("b"), None, None]).unwrap();
    let runs = selected(
        &words,
        method("Expr.rle", col("s"), &no_arguments()).unwrap(),
    );
    let fields = runs.struct_().expect("a struct");
    assert_eq!(
        fields.field_by_name("value").unwrap().dtype(),
        &DataType::String
    );
    let lengths: Vec<Option<u32>> = fields
        .field_by_name("len")
        .unwrap()
        .u32()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(lengths, [Some(2), Some(1), Some(2)]);
}

/// A date is stored as the days since 1970-01-01 in 32 bits (2020-01-01 is 18262), a
/// `Datetime`, a `Duration` and a `Time` in 64 bits of the unit they count in (2020-01-01 is
/// 1577836800000000 microseconds, 1500 milliseconds is 1500, 01:00:00 is 3600000000000
/// nanoseconds), and an integer, a string and a Boolean as they are. As Python Polars 2.2.0
/// gives.
#[test]
fn to_physical_gives_the_values_as_they_are_stored() {
    let days = Series::new("d".into(), [Some(18262_i32), None, Some(1)])
        .cast(&DataType::Date)
        .unwrap();
    let datetimes = Series::new(
        "m".into(),
        [Some(1_577_836_800_000_000_i64), None, Some(1_000_000)],
    )
    .cast(&DataType::Datetime(TimeUnit::Microseconds, None))
    .unwrap();
    let lengths = Series::new("l".into(), [Some(1500_i64), None, Some(0)])
        .cast(&DataType::Duration(TimeUnit::Milliseconds))
        .unwrap();
    let times = Series::new(
        "t".into(),
        [Some(3_600_000_000_000_i64), None, Some(1_000_000_000)],
    )
    .cast(&DataType::Time)
    .unwrap();
    let frame = DataFrame::new(
        3,
        vec![
            days.into(),
            datetimes.into(),
            lengths.into(),
            times.into(),
            Series::new("i".into(), [Some(1_i64), None, Some(3)]).into(),
            Series::new("s".into(), [Some("a"), None, Some("c")]).into(),
            Series::new("b".into(), [Some(true), None, Some(false)]).into(),
        ],
    )
    .unwrap();
    let stored = |name: &str| {
        selected(
            &frame,
            method("Expr.to_physical", col(name), &no_arguments()).expect("the method builds"),
        )
    };
    let integer_values = |name: &str| -> Vec<Option<i64>> {
        stored(name)
            .cast(&DataType::Int64)
            .unwrap()
            .i64()
            .unwrap()
            .iter()
            .collect()
    };
    assert_eq!(stored("d").dtype(), &DataType::Int32);
    assert_eq!(integer_values("d"), [Some(18262), None, Some(1)]);
    assert_eq!(stored("m").dtype(), &DataType::Int64);
    assert_eq!(
        integer_values("m"),
        [Some(1_577_836_800_000_000), None, Some(1_000_000)]
    );
    assert_eq!(stored("l").dtype(), &DataType::Int64);
    assert_eq!(integer_values("l"), [Some(1500), None, Some(0)]);
    assert_eq!(stored("t").dtype(), &DataType::Int64);
    assert_eq!(
        integer_values("t"),
        [Some(3_600_000_000_000), None, Some(1_000_000_000)]
    );
    assert_eq!(stored("i").dtype(), &DataType::Int64);
    assert_eq!(integer_values("i"), [Some(1), None, Some(3)]);
    assert_eq!(stored("s").dtype(), &DataType::String);
    assert_eq!(stored("b").dtype(), &DataType::Boolean);
    // The count is kept, a null staying a null.
    assert_eq!(stored("d").len(), 3);
    assert_eq!(stored("d").null_count(), 1);
}

/// A decimal of scale 2 is stored as 128 bits of its digits: 1.50 as 150 and -0.25 as -25, as Python
/// Polars 2.2.0 gives.
#[test]
fn to_physical_gives_the_digits_of_a_decimal_as_a_number_of_128_bits() {
    let decimals = Series::new("c".into(), [Some(1.5_f64), None, Some(-0.25)])
        .cast(&DataType::Decimal(10, 2))
        .unwrap();
    let frame = DataFrame::new(3, vec![decimals.into()]).unwrap();
    let stored = selected(
        &frame,
        method("Expr.to_physical", col("c"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(stored.dtype(), &DataType::Int128);
    let values: Vec<Option<i128>> = (0..3)
        .map(|at| match stored.get(at).unwrap() {
            polars::prelude::AnyValue::Int128(value) => Some(value),
            polars::prelude::AnyValue::Null => None,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(values, [Some(150), None, Some(-25)]);
}

/// The same inside a list, an array and a struct: a list of dates is a list of integers of 32 bits,
/// an array of dates an array of them of the same width, and a struct keeps its fields, each as it
/// is stored. As Python Polars 2.2.0 gives.
#[test]
fn to_physical_gives_the_same_inside_a_list_an_array_and_a_struct() {
    let days = ListChunked::from_iter([
        Some(
            Series::new("".into(), [Some(18262_i32)])
                .cast(&DataType::Date)
                .unwrap(),
        ),
        None,
        Some(
            Series::new("".into(), [Some(1_i32), None])
                .cast(&DataType::Date)
                .unwrap(),
        ),
    ])
    .into_series()
    .with_name("l".into());
    let frame = DataFrame::new(3, vec![days.clone().into()]).unwrap();
    let stored = selected(
        &frame,
        method("Expr.to_physical", col("l"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(stored.dtype(), &DataType::List(Box::new(DataType::Int32)));
    let first = stored.list().unwrap().get_as_series(0).unwrap();
    assert_eq!(first.i32().unwrap().get(0), Some(18262));
    let third = stored.list().unwrap().get_as_series(2).unwrap();
    assert_eq!(
        third.i32().unwrap().iter().collect::<Vec<_>>(),
        [Some(1), None]
    );
    // An array of dates of the width 2.
    let pairs = ListChunked::from_iter([
        Some(
            Series::new("".into(), [18262_i32, 1])
                .cast(&DataType::Date)
                .unwrap(),
        ),
        None,
    ])
    .into_series()
    .with_name("a".into())
    .cast(&DataType::Array(Box::new(DataType::Date), 2))
    .unwrap();
    let frame = DataFrame::new(2, vec![pairs.into()]).unwrap();
    let stored = selected(
        &frame,
        method("Expr.to_physical", col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(
        stored.dtype(),
        &DataType::Array(Box::new(DataType::Int32), 2)
    );
    // A struct of a date and a string.
    let days = Series::new("d".into(), [Some(18262_i32), None, Some(1)])
        .cast(&DataType::Date)
        .unwrap();
    let strings = Series::new("s".into(), [Some("a"), None, Some("c")]);
    let made = polars::prelude::StructChunked::from_series("st".into(), 3, [days, strings].iter())
        .unwrap()
        .into_series();
    let frame = DataFrame::new(3, vec![made.into()]).unwrap();
    let stored = selected(
        &frame,
        method("Expr.to_physical", col("st"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(
        stored.dtype(),
        &DataType::Struct(vec![
            polars::prelude::Field::new("d".into(), DataType::Int32),
            polars::prelude::Field::new("s".into(), DataType::String),
        ])
    );
    let fields = stored.struct_().unwrap();
    assert_eq!(
        fields
            .field_by_name("d")
            .unwrap()
            .i32()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some(18262), None, Some(1)]
    );
}

/// Each array is reversed in place, a null among its elements moving with its index, a null array
/// staying null, and the width and the inner dtype kept: [1, null, 3] is [3, null, 1], and the
/// null array and [7, 8, 9] give null and [9, 8, 7]. As Python Polars 2.2.0 gives of
/// `arr.eval(element().reverse())`.
#[test]
fn arr_reverse_reverses_each_array_and_keeps_its_width_and_dtype() {
    let arrays = ListChunked::from_iter([
        Some(Series::new("".into(), [Some(1_i64), None, Some(3)])),
        None,
        Some(Series::new("".into(), [Some(7_i64), Some(8), Some(9)])),
    ])
    .into_series()
    .with_name("a".into())
    .cast(&DataType::Array(Box::new(DataType::Int64), 3))
    .unwrap();
    let frame = DataFrame::new(3, vec![arrays.into()]).unwrap();
    let reversed = selected(
        &frame,
        method("Expr.arr.reverse", col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(
        reversed.dtype(),
        &DataType::Array(Box::new(DataType::Int64), 3)
    );
    let as_lists = reversed
        .cast(&DataType::List(Box::new(DataType::Int64)))
        .unwrap();
    let lists = as_lists.list().unwrap();
    let read = |at: usize| {
        lists
            .get_as_series(at)
            .map(|row| row.i64().unwrap().iter().collect::<Vec<_>>())
    };
    assert_eq!(read(0), Some(vec![Some(3), None, Some(1)]));
    assert_eq!(read(1), None);
    assert_eq!(read(2), Some(vec![Some(9), Some(8), Some(7)]));
    // Strings, whose reversal is of the elements and not of the characters.
    let words = ListChunked::from_iter([Some(Series::new("".into(), ["xy", "z"])), None])
        .into_series()
        .with_name("a".into())
        .cast(&DataType::Array(Box::new(DataType::String), 2))
        .unwrap();
    let frame = DataFrame::new(2, vec![words.into()]).unwrap();
    let reversed = selected(
        &frame,
        method("Expr.arr.reverse", col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(
        reversed.dtype(),
        &DataType::Array(Box::new(DataType::String), 2)
    );
    let as_lists = reversed
        .cast(&DataType::List(Box::new(DataType::String)))
        .unwrap();
    let first = as_lists.list().unwrap().get_as_series(0).unwrap();
    assert_eq!(
        first.str().unwrap().iter().collect::<Vec<_>>(),
        [Some("z"), Some("xy")]
    );
}
