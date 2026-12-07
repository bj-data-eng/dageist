//! The nine methods that follow another column, look for a value or ask what a dtype holds, built
//! through the catalogue and run on small tables. The expected values are written here by hand: each
//! is arithmetic or what Python Polars 2.2.0 gives, and the test says which.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, NULL, TimeUnit, col, df, lit};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{expression_arg, flag, many, method, none, run};

/// The frame `frame` selected through `expression`, as the column `out`.
fn selected(frame: &DataFrame, expression: Expr) -> DataFrame {
    run(frame.clone().lazy().select([expression.alias("out")]))
}

fn whole(frame: &DataFrame, expression: Expr) -> Vec<Option<i64>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .i64()
        .expect("whole numbers")
        .iter()
        .collect()
}

fn text(frame: &DataFrame, expression: Expr) -> Vec<Option<String>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .str()
        .expect("text")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn flags(frame: &DataFrame, expression: Expr) -> Vec<Option<bool>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .bool()
        .expect("flags")
        .iter()
        .collect()
}

fn positions(frame: &DataFrame, expression: Expr) -> Vec<Option<u32>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .u32()
        .expect("places")
        .iter()
        .collect()
}

fn given(name: &'static str, argument: Argument) -> Arguments {
    Arguments::new().with(name, argument)
}

/// The dtype of the column `out` of `frame` selected through `expression`.
fn dtype_of(frame: &DataFrame, expression: Expr) -> DataType {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .dtype()
        .clone()
}

/// Four rows, with the key `by` that ranks the rows 20, 30, 10, 40 from the lowest to the highest.
fn ranked() -> DataFrame {
    df!(
        "x" => [10_i64, 20, 30, 40],
        "by" => [3_i64, 1, 2, 5],
        "s" => ["a", "b", "c", "d"],
    )
    .unwrap()
}

/// The value of `x` where `by` is the lowest, 1, is 20, and where it is the highest, 5, is 40: what
/// `pl.col("x").min_by("by")` and `max_by("by")` give of the table in Python Polars 2.2.0, and the same
/// of a column of text, which is the value and not the key.
#[test]
fn min_by_and_max_by_give_the_value_where_the_key_is_lowest_and_highest() {
    let frame = ranked();
    let by = given("by", expression_arg(col("by")));
    let lowest = method("Expr.min_by", col("x"), &by).unwrap();
    assert_eq!(whole(&frame, lowest), [Some(20)]);
    let highest = method("Expr.max_by", col("x"), &by).unwrap();
    assert_eq!(whole(&frame, highest), [Some(40)]);
    let named = method("Expr.min_by", col("s"), &by).unwrap();
    assert_eq!(text(&frame, named), [Some("b".to_owned())]);
    let named = method("Expr.max_by", col("s"), &by).unwrap();
    assert_eq!(text(&frame, named), [Some("d".to_owned())]);
    let missing = method("Expr.min_by", col("x"), &none());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "by"
    ));
    let missing = method("Expr.max_by", col("x"), &none());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "by"
    ));
}

/// The rows whose key is the highest are the ones it gives: with the keys 3, 1, 2, 5 the two largest
/// are the rows 40 and 10, and the two smallest 20 and 30, which Python Polars 2.2.0 gives for
/// `top_k_by("by", 2)` and `bottom_k_by("by", 2)`. The order of the rows it gives is not what Polars
/// promises, and the in-memory and the streaming engines give it differently, so the rows are
/// compared sorted. A reversed key ranks the other way, so the two calls swap what they give, and a
/// count that is not given is 5, which is all four rows.
#[test]
fn top_k_by_and_bottom_k_by_give_the_values_of_the_highest_and_lowest_keys() {
    let frame = ranked();
    let two = |reverse: Option<bool>| {
        let mut arguments = Arguments::new()
            .with("by", expression_arg(col("by")))
            .with("k", expression_arg(lit(2)));
        if let Some(reverse) = reverse {
            arguments = arguments.with("reverse", flag(reverse));
        }
        arguments
    };
    let sorted = |mut values: Vec<Option<i64>>| {
        values.sort();
        values
    };
    let top = |reverse| {
        sorted(whole(
            &frame,
            method("Expr.top_k_by", col("x"), &two(reverse)).unwrap(),
        ))
    };
    let bottom = |reverse| {
        sorted(whole(
            &frame,
            method("Expr.bottom_k_by", col("x"), &two(reverse)).unwrap(),
        ))
    };
    assert_eq!(top(None), [Some(10), Some(40)]);
    assert_eq!(top(Some(false)), [Some(10), Some(40)]);
    assert_eq!(top(Some(true)), [Some(20), Some(30)]);
    assert_eq!(bottom(None), [Some(20), Some(30)]);
    assert_eq!(bottom(Some(false)), [Some(20), Some(30)]);
    assert_eq!(bottom(Some(true)), [Some(10), Some(40)]);
    let by = Arguments::new().with("by", expression_arg(col("by")));
    let all = method("Expr.top_k_by", col("x"), &by).unwrap();
    assert_eq!(
        sorted(whole(&frame, all)),
        [Some(10), Some(20), Some(30), Some(40)],
        "five is the default count"
    );
    let named = method("Expr.top_k_by", col("s"), &two(None)).unwrap();
    let mut named = text(&frame, named);
    named.sort();
    assert_eq!(named, [Some("a".to_owned()), Some("d".to_owned())]);
}

/// A count that is not given is 5, as Python Polars 2.2.0 gives of `top_k_by("k")` and
/// `bottom_k_by("k")` on a column of seven rows: the five rows of the highest keys and of the lowest.
#[test]
fn top_k_by_and_bottom_k_by_give_five_rows_where_no_count_is_given() {
    let frame = df!("x" => [1i64, 2, 3, 4, 5, 6, 7], "by" => [1i64, 2, 3, 4, 5, 6, 7]).unwrap();
    let by = Arguments::new().with("by", expression_arg(col("by")));
    let sorted = |mut values: Vec<Option<i64>>| {
        values.sort();
        values
    };
    let top = method("Expr.top_k_by", col("x"), &by).unwrap();
    assert_eq!(
        sorted(whole(&frame, top)),
        [Some(3), Some(4), Some(5), Some(6), Some(7)]
    );
    let bottom = method("Expr.bottom_k_by", col("x"), &by).unwrap();
    assert_eq!(
        sorted(whole(&frame, bottom)),
        [Some(1), Some(2), Some(3), Some(4), Some(5)]
    );
}

/// The key is one expression and the flag one flag: a list of keys, a list of flags and a call with
/// no key are no call, though Python takes a list of each, which waits for a typed list kind.
#[test]
fn top_k_by_and_bottom_k_by_take_one_key_and_one_flag() {
    let one = Arguments::new()
        .with("by", expression_arg(col("by")))
        .with("k", expression_arg(lit(1)));
    for id in ["Expr.top_k_by", "Expr.bottom_k_by"] {
        assert!(method(id, col("x"), &one).is_ok(), "{id}");
        let keys = Arguments::new().with(
            "by",
            many(vec![expression_arg(col("b1")), expression_arg(col("b2"))]),
        );
        assert!(
            matches!(
                method(id, col("x"), &keys),
                Err(BuildError::WrongKind { parameter, .. }) if parameter == "by"
            ),
            "{id}: a list of keys"
        );
        let flags = one
            .clone()
            .with("reverse", many(vec![flag(false), flag(true)]));
        assert!(
            matches!(
                method(id, col("x"), &flags),
                Err(BuildError::WrongKind { parameter, .. }) if parameter == "reverse"
            ),
            "{id}: a list of flags"
        );
        assert!(
            matches!(
                method(id, col("x"), &none()),
                Err(BuildError::Missing { parameter }) if parameter == "by"
            ),
            "{id}: no key"
        );
    }
}

/// The dot product of 1, 2, 3 and 4, 5, 6 is 4 + 10 + 18, which is 32 and is what Python Polars 2.2.0
/// gives of `dot`. The products are of the dtype of the values and the sum is of 64 bits: 100 times 100
/// in 8 bits wraps to 16, so two of them add up to 32 and not to 20000, which Python Polars 2.2.0 gives
/// too. A whole number and a float give a float, 11.0 for 1, 2, 3 and 0.5, 1.5, 2.5.
#[test]
fn dot_adds_up_the_products_of_the_values() {
    let frame = df!(
        "x" => [1_i64, 2, 3],
        "y" => [4_i64, 5, 6],
        "f" => [0.5_f64, 1.5, 2.5],
    )
    .unwrap();
    let other = |name: &str| given("other", expression_arg(col(name)));
    let product = method("Expr.dot", col("x"), &other("y")).unwrap();
    assert_eq!(whole(&frame, product), [Some(32)]);
    let mixed = method("Expr.dot", col("x"), &other("f")).unwrap();
    let selected = selected(&frame, mixed);
    let found = selected.column("out").unwrap().f64().unwrap();
    assert_eq!(found.len(), 1);
    assert!((found.get(0).unwrap() - 11.0).abs() < 1e-12);
    let narrow = df!(
        "x" => [100_i64, 100],
        "y" => [100_i64, 100],
    )
    .unwrap()
    .lazy()
    .select([col("x").cast(DataType::Int8), col("y").cast(DataType::Int8)])
    .collect()
    .unwrap();
    let wide = method("Expr.dot", col("x"), &other("y")).unwrap();
    assert_eq!(dtype_of(&narrow, wide.clone()), DataType::Int64);
    assert_eq!(whole(&narrow, wide), [Some(32)]);
    let missing = method("Expr.dot", col("x"), &none());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "other"
    ));
}

/// The place of the first row that holds the value: 20 is at 1 in 10, 20, 30, 20, a value that is
/// not there has none, and a null is looked for as a value, so the first null of 1, null, 3, null is
/// at 1. What Python Polars 2.2.0 gives of `index_of` is a number of the dtype of an index.
#[test]
fn index_of_gives_the_place_of_the_first_row_that_holds_the_value() {
    let frame = df!(
        "x" => [10_i64, 20, 30, 20],
        "n" => [Some(1_i64), None, Some(3), None],
    )
    .unwrap();
    let element = |value: Expr| given("element", expression_arg(value));
    let of = |receiver: &str, value: Expr| {
        positions(
            &frame,
            method("Expr.index_of", col(receiver), &element(value)).unwrap(),
        )
    };
    assert_eq!(of("x", lit(20)), [Some(1)]);
    assert_eq!(of("x", lit(30)), [Some(2)]);
    assert_eq!(of("x", lit(99)), [None]);
    assert_eq!(of("n", lit(3)), [Some(2)]);
    assert_eq!(of("n", lit(NULL)), [Some(1)]);
    assert_eq!(of("x", lit(NULL)), [None]);
    let missing = method("Expr.index_of", col("x"), &none());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "element"
    ));
}

/// A column is empty where the table has no rows, which is a table of none, and a column of nulls is
/// not empty unless the nulls are told not to count: as Python Polars 2.2.0 gives, a column of two
/// nulls is not empty and is where `ignore_nulls` is set, and a column of whole numbers is empty in
/// neither case.
#[test]
fn is_empty_says_whether_a_column_has_no_rows_and_no_values_where_asked() {
    let full = df!("x" => [10_i64, 20]).unwrap();
    let none_at_all = full.head(Some(0));
    let nulls = df!("x" => [None::<i64>, None]).unwrap();
    let said = |frame: &DataFrame, ignore_nulls: Option<bool>| {
        let arguments = ignore_nulls
            .map(|set| given("ignore_nulls", flag(set)))
            .unwrap_or_default();
        flags(
            frame,
            method("Expr.is_empty", col("x"), &arguments).unwrap(),
        )
    };
    assert_eq!(said(&full, None), [Some(false)]);
    assert_eq!(said(&none_at_all, None), [Some(true)]);
    assert_eq!(said(&nulls, None), [Some(false)]);
    assert_eq!(said(&nulls, Some(false)), [Some(false)]);
    assert_eq!(said(&nulls, Some(true)), [Some(true)]);
    assert_eq!(said(&full, Some(true)), [Some(false)]);
    assert_eq!(said(&none_at_all, Some(true)), [Some(true)]);
}

/// The least and the greatest value a dtype holds, as Python Polars 2.2.0 gives them: -128 and 127
/// of a whole number of 8 bits, 0 and 65535 of one of 16 bits with no sign, the infinities of a float,
/// and for a date the least and the greatest of the whole numbers of 32 bits it counts days as, which
/// it gives as those and not as a date.
#[test]
fn lower_bound_and_upper_bound_give_the_least_and_the_greatest_value_a_dtype_holds() {
    let frame = df!("x" => [1_i64]).unwrap();
    let typed = |dtype: DataType| {
        frame
            .clone()
            .lazy()
            .select([col("x").cast(dtype).alias("x")])
            .collect()
            .unwrap()
    };
    let bound = |id: &str, dtype: DataType| {
        let frame = typed(dtype);
        let built = method(id, col("x"), &none()).unwrap();
        let found = selected(&frame, built);
        let column = found.column("out").unwrap();
        (
            column.dtype().clone(),
            column
                .cast(&DataType::Float64)
                .unwrap()
                .f64()
                .unwrap()
                .get(0),
        )
    };
    assert_eq!(
        bound("Expr.lower_bound", DataType::Int8),
        (DataType::Int8, Some(-128.0))
    );
    assert_eq!(
        bound("Expr.upper_bound", DataType::Int8),
        (DataType::Int8, Some(127.0))
    );
    assert_eq!(
        bound("Expr.lower_bound", DataType::UInt16),
        (DataType::UInt16, Some(0.0))
    );
    assert_eq!(
        bound("Expr.upper_bound", DataType::UInt16),
        (DataType::UInt16, Some(65_535.0))
    );
    assert_eq!(
        bound("Expr.lower_bound", DataType::Float64),
        (DataType::Float64, Some(f64::NEG_INFINITY))
    );
    assert_eq!(
        bound("Expr.upper_bound", DataType::Float64),
        (DataType::Float64, Some(f64::INFINITY))
    );
    assert_eq!(
        bound("Expr.lower_bound", DataType::Date),
        (DataType::Int32, Some(f64::from(i32::MIN)))
    );
    assert_eq!(
        bound("Expr.upper_bound", DataType::Date),
        (DataType::Int32, Some(f64::from(i32::MAX)))
    );
    let moment = DataType::Datetime(TimeUnit::Microseconds, None);
    assert_eq!(bound("Expr.lower_bound", moment.clone()).0, DataType::Int64);
    assert_eq!(bound("Expr.upper_bound", moment).0, DataType::Int64);
}
