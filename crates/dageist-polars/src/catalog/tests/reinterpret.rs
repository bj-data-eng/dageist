//! `Expr.reinterpret`, built through the catalogue and run on small tables. The expected values are
//! written here by hand, each as Python Polars 2.2.0 gives it of `pl.col("a").reinterpret(...)`
//! on a series of the dtype named, and the test says which.

use polars::prelude::{DataFrame, DataType, IntoLazy, NamedFrom, Series, col};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, method, run};

/// What a call is given: `signed`, as a document gives a Boolean.
fn signed(set: bool) -> Arguments {
    Arguments::new().with("signed", boolean(set))
}

/// What a call is given: a `dtype`.
fn dtype(dtype: DataType) -> Arguments {
    Arguments::new().with("dtype", Argument::Dtype(dtype))
}

/// The series `values` reinterpreted as `arguments` say, in a select, as the column `out`.
fn reinterpreted(values: Series, arguments: &Arguments) -> Series {
    let built = method("Expr.reinterpret", col("a"), arguments).expect("the method builds");
    let frame = DataFrame::new(values.len(), vec![values.into()]).expect("one column");
    run(frame.lazy().select([built.alias("out")]))
        .column("out")
        .expect("a column")
        .as_materialized_series()
        .clone()
}

/// The values of `series` as strings, where a dtype has no accessor that holds them all.
fn strings(series: &Series) -> Vec<Option<String>> {
    series
        .cast(&DataType::String)
        .expect("a cast to `String`")
        .str()
        .expect("a string")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn some_string(string: &str) -> Option<String> {
    Some(string.to_owned())
}

/// A negative integer is the bits of an unsigned one: Python Polars 2.2.0 gives, of the `Int64`
/// values -1, a null, 5 and the lowest, `UInt64` 18446744073709551615, a null, 5 and
/// 9223372036854775808, by `signed=False` and by `dtype=pl.UInt64` alike, and keeps the null.
#[test]
fn the_bits_of_a_negative_integer_are_an_unsigned_one() {
    let values = || Series::new("a".into(), [Some(-1_i64), None, Some(5), Some(i64::MIN)]);
    let expected = [
        Some(u64::MAX),
        None,
        Some(5),
        Some(9_223_372_036_854_775_808),
    ];
    for arguments in [signed(false), dtype(DataType::UInt64)] {
        let result = reinterpreted(values(), &arguments);
        assert_eq!(result.dtype(), &DataType::UInt64);
        assert_eq!(
            result.u64().expect("u64").iter().collect::<Vec<_>>(),
            expected
        );
    }
}

/// `signed=True` reads an unsigned integer as the signed one of its width: Python Polars 2.2.0
/// gives, of the `UInt8` values 255, 128, 127 and a null, `Int8` -1, -128, 127 and a null, by
/// `signed=True` and by `dtype=pl.Int8`, and, of the `UInt64` values 2^64 - 1, 2^63 and a null,
/// `Int64` -1, the lowest and a null.
#[test]
fn the_bits_of_an_unsigned_integer_are_a_signed_one() {
    let small = || Series::new("a".into(), [Some(255_u8), Some(128), Some(127), None]);
    for arguments in [signed(true), dtype(DataType::Int8)] {
        let result = reinterpreted(small(), &arguments);
        assert_eq!(result.dtype(), &DataType::Int8);
        assert_eq!(
            result.i8().expect("i8").iter().collect::<Vec<_>>(),
            [Some(-1), Some(-128), Some(127), None]
        );
    }
    let wide = Series::new("a".into(), [Some(u64::MAX), Some(1_u64 << 63), None]);
    let result = reinterpreted(wide, &signed(true));
    assert_eq!(result.dtype(), &DataType::Int64);
    assert_eq!(
        result.i64().expect("i64").iter().collect::<Vec<_>>(),
        [Some(-1), Some(i64::MIN), None]
    );
}

/// The bits of a float are an integer of its width and back: Python Polars 2.2.0 gives, of the
/// `Float64` values 1.5, -1.5, 0.0 and a null, `Int64` 4609434218613702656, -4613937818241073152, 0
/// and a null, and `UInt64` 4609434218613702656, 13832806255468478464, 0 and a null; of the `Int32`
/// values 1065353216, 1, -1 and a null, `Float32` 1.0, 1.401298464324817e-45, a NaN and a null; of
/// the `Float32` values 1.5, -2.5 and a null, `Int32` 1069547520, -1071644672 and a null, and
/// `UInt32` 1069547520, 3223322624 and a null.
#[test]
fn the_bits_of_a_float_are_an_integer_of_its_width_and_back() {
    let floats = || Series::new("a".into(), [Some(1.5_f64), Some(-1.5), Some(0.0), None]);
    let result = reinterpreted(floats(), &dtype(DataType::Int64));
    assert_eq!(result.dtype(), &DataType::Int64);
    assert_eq!(
        result.i64().expect("i64").iter().collect::<Vec<_>>(),
        [
            Some(4_609_434_218_613_702_656),
            Some(-4_613_937_818_241_073_152),
            Some(0),
            None
        ]
    );
    let result = reinterpreted(floats(), &dtype(DataType::UInt64));
    assert_eq!(
        result.u64().expect("u64").iter().collect::<Vec<_>>(),
        [
            Some(4_609_434_218_613_702_656),
            Some(13_832_806_255_468_478_464),
            Some(0),
            None
        ]
    );
    let integer = Series::new(
        "a".into(),
        [Some(1_065_353_216_i32), Some(1), Some(-1), None],
    );
    let result = reinterpreted(integer, &dtype(DataType::Float32));
    assert_eq!(result.dtype(), &DataType::Float32);
    let found: Vec<_> = result.f32().expect("f32").iter().collect();
    assert_eq!(found[0], Some(1.0));
    // The smallest positive value a `Float32` holds, which Python prints as 1.401298464324817e-45.
    assert_eq!(found[1], Some(f32::from_bits(1)));
    assert!(found[2].is_some_and(f32::is_nan));
    assert_eq!(found[3], None);
    let singles = || Series::new("a".into(), [Some(1.5_f32), Some(-2.5), None]);
    let result = reinterpreted(singles(), &dtype(DataType::Int32));
    assert_eq!(
        result.i32().expect("i32").iter().collect::<Vec<_>>(),
        [Some(1_069_547_520), Some(-1_071_644_672), None]
    );
    let result = reinterpreted(singles(), &dtype(DataType::UInt32));
    assert_eq!(
        result.u32().expect("u32").iter().collect::<Vec<_>>(),
        [Some(1_069_547_520), Some(3_223_322_624), None]
    );
}

/// `signed` changes integers only: Python Polars 2.2.0 gives, of `Float32` values 1.5, -2.5 and a
/// null, the same `Float32` values by `signed=False` and by `signed=True`, and of a `Float64` 1.5
/// and a null by `signed=False` the same `Float64`.
#[test]
fn signed_leaves_a_float_as_it_is() {
    for set in [false, true] {
        let result = reinterpreted(
            Series::new("a".into(), [Some(1.5_f32), Some(-2.5), None]),
            &signed(set),
        );
        assert_eq!(result.dtype(), &DataType::Float32);
        assert_eq!(
            result.f32().expect("f32").iter().collect::<Vec<_>>(),
            [Some(1.5), Some(-2.5), None]
        );
    }
    let result = reinterpreted(
        Series::new("a".into(), [Some(1.5_f64), None]),
        &signed(false),
    );
    assert_eq!(result.dtype(), &DataType::Float64);
    assert_eq!(
        result.f64().expect("f64").iter().collect::<Vec<_>>(),
        [Some(1.5), None]
    );
}

/// The widest integers: Python Polars 2.2.0 gives, of the `Int128` values -1, 1 and a null,
/// `UInt128` 340282366920938463463374607431768211455, 1 and a null by `signed=False`, and, of the
/// `UInt128` values 2^128 - 1 and a null, `Int128` -1 and a null by `dtype=pl.Int128`.
#[test]
fn the_widest_integers_are_each_the_bits_of_the_other() {
    let signed_values = Series::new("a".into(), [Some(-1_i64), Some(1), None])
        .cast(&DataType::Int128)
        .expect("a cast");
    let result = reinterpreted(signed_values, &signed(false));
    assert_eq!(result.dtype(), &DataType::UInt128);
    assert_eq!(
        strings(&result),
        [
            some_string("340282366920938463463374607431768211455"),
            some_string("1"),
            None
        ]
    );
    let unsigned_values = reinterpreted(
        Series::new("a".into(), [Some(-1_i64), None])
            .cast(&DataType::Int128)
            .expect("a cast"),
        &signed(false),
    )
    .with_name("a".into());
    let result = reinterpreted(unsigned_values, &dtype(DataType::Int128));
    assert_eq!(result.dtype(), &DataType::Int128);
    assert_eq!(strings(&result), [some_string("-1"), None]);
}

/// A decimal is reinterpreted as `Int128` by its unscaled value, and stays a decimal for `signed`:
/// Python Polars 2.2.0 gives, of `Decimal(10, 2)` 1.00, a null and -3.00, `Int128` 100, a null and
/// -300 by `dtype=pl.Int128`, and the same `Decimal(10, 2)` values by `signed=False` and by
/// `signed=True`.
#[test]
fn a_decimal_is_its_unscaled_value_as_an_integer() {
    let decimals = || {
        Series::new("a".into(), [Some(1_i64), None, Some(-3)])
            .cast(&DataType::Decimal(10, 2))
            .expect("a decimal")
    };
    let result = reinterpreted(decimals(), &dtype(DataType::Int128));
    assert_eq!(result.dtype(), &DataType::Int128);
    assert_eq!(
        strings(&result),
        [some_string("100"), None, some_string("-300")]
    );
    for set in [false, true] {
        let result = reinterpreted(decimals(), &signed(set));
        assert_eq!(result.dtype(), &DataType::Decimal(10, 2));
        assert_eq!(
            strings(&result),
            [some_string("1.00"), None, some_string("-3.00")]
        );
    }
}

/// The two parameters are one and not the other: Python Polars 2.2.0 refuses a call that gives
/// neither, one that gives both and one that gives `signed=None` alone with the `ValueError`
/// `reinterpret requires exactly one of `signed` or `dtype` to be specified`, and takes
/// `signed=None` beside a dtype as a call of the dtype alone.
#[test]
fn a_call_gives_signed_or_a_dtype_and_not_both_and_not_neither() {
    const WORDS: &str = "reinterpret requires exactly one of `signed` or `dtype` to be specified";
    let refused = |arguments: &Arguments| match method("Expr.reinterpret", col("a"), arguments) {
        Err(BuildError::Rejected(error)) => error.to_string(),
        other => panic!("expected Python's refusal, found {:?}", other.map(|_| ())),
    };
    let neither = Arguments::new();
    let both = signed(true).with("dtype", Argument::Dtype(DataType::UInt64));
    let none_alone = Arguments::new().with("signed", Argument::Boolean(None));
    for arguments in [&neither, &both, &none_alone] {
        assert!(refused(arguments).contains(WORDS), "{}", refused(arguments));
    }
    let none_and_a_dtype = Arguments::new()
        .with("signed", Argument::Boolean(None))
        .with("dtype", Argument::Dtype(DataType::UInt64));
    let result = reinterpreted(
        Series::new("a".into(), [Some(-1_i64), None]),
        &none_and_a_dtype,
    );
    assert_eq!(result.dtype(), &DataType::UInt64);
    assert_eq!(
        result.u64().expect("u64").iter().collect::<Vec<_>>(),
        [Some(u64::MAX), None]
    );
}

/// An argument of the wrong kind is refused: a string where a Boolean is expected and a Boolean
/// where a dtype is expected.
#[test]
fn an_argument_of_the_wrong_kind_is_refused() {
    let word = Arguments::new().with("signed", Argument::Choice("yes".to_owned()));
    assert!(method("Expr.reinterpret", col("a"), &word).is_err());
    let boolean_for_a_dtype = Arguments::new().with("dtype", boolean(true));
    assert!(method("Expr.reinterpret", col("a"), &boolean_for_a_dtype).is_err());
}
