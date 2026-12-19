//! The nine methods that follow another column, look for a value or ask what a dtype holds, built
//! through the catalogue and run on small tables. The expected values are written here by hand:
//! each is arithmetic or what Python Polars 2.2.0 gives, and the test says which.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, NULL, TimeUnit, col, df, lit};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, expression_arg, integers, many, method, no_arguments, run, step};

/// The frame `frame` selected through `expression`, as the column `out`.
fn selected(frame: &DataFrame, expression: Expr) -> DataFrame {
    run(frame.clone().lazy().select([expression.alias("out")]))
}

fn integer_values(frame: &DataFrame, expression: Expr) -> Vec<Option<i64>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .i64()
        .expect("integers")
        .iter()
        .collect()
}

fn string_values(frame: &DataFrame, expression: Expr) -> Vec<Option<String>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .str()
        .expect("a string")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn booleans(frame: &DataFrame, expression: Expr) -> Vec<Option<bool>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .bool()
        .expect("flags")
        .iter()
        .collect()
}

fn indices(frame: &DataFrame, expression: Expr) -> Vec<Option<u32>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .u32()
        .expect("indices")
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
/// `pl.col("x").min_by("by")` and `max_by("by")` give of the table in Python Polars 2.2.0, and the
/// same of a column of strings, which is the value and not the key.
#[test]
fn min_by_and_max_by_give_the_value_where_the_key_is_lowest_and_highest() {
    let frame = ranked();
    let by = given("by", expression_arg(col("by")));
    let lowest = method("Expr.min_by", col("x"), &by).unwrap();
    assert_eq!(integer_values(&frame, lowest), [Some(20)]);
    let highest = method("Expr.max_by", col("x"), &by).unwrap();
    assert_eq!(integer_values(&frame, highest), [Some(40)]);
    let named = method("Expr.min_by", col("s"), &by).unwrap();
    assert_eq!(string_values(&frame, named), [Some("b".to_owned())]);
    let named = method("Expr.max_by", col("s"), &by).unwrap();
    assert_eq!(string_values(&frame, named), [Some("d".to_owned())]);
    let missing = method("Expr.min_by", col("x"), &no_arguments());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "by"
    ));
    let missing = method("Expr.max_by", col("x"), &no_arguments());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "by"
    ));
}

/// The rows whose key is the highest are the ones it gives: with the keys 3, 1, 2, 5 the two
/// largest are the rows 40 and 10, and the two smallest 20 and 30, which Python Polars 2.2.0 gives
/// for `top_k_by("by", 2)` and `bottom_k_by("by", 2)`. The order of the rows it gives is not what
/// Polars promises, and the in-memory and the streaming engines give it differently, so the rows
/// are compared sorted. A reversed key ranks the other way, so the two calls swap what they give,
/// and a count that is not given is 5, which is all four rows.
#[test]
fn top_k_by_and_bottom_k_by_give_the_values_of_the_highest_and_lowest_keys() {
    let frame = ranked();
    let two = |reverse: Option<bool>| {
        let mut arguments = Arguments::new()
            .with("by", expression_arg(col("by")))
            .with("k", expression_arg(lit(2)));
        if let Some(reverse) = reverse {
            arguments = arguments.with("reverse", boolean(reverse));
        }
        arguments
    };
    let sorted = |mut values: Vec<Option<i64>>| {
        values.sort();
        values
    };
    let top = |reverse| {
        sorted(integer_values(
            &frame,
            method("Expr.top_k_by", col("x"), &two(reverse)).unwrap(),
        ))
    };
    let bottom = |reverse| {
        sorted(integer_values(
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
        sorted(integer_values(&frame, all)),
        [Some(10), Some(20), Some(30), Some(40)],
        "five is the default count"
    );
    let named = method("Expr.top_k_by", col("s"), &two(None)).unwrap();
    let mut named = string_values(&frame, named);
    named.sort();
    assert_eq!(named, [Some("a".to_owned()), Some("d".to_owned())]);
}

/// A count that is not given is 5, as Python Polars 2.2.0 gives of `top_k_by("k")` and
/// `bottom_k_by("k")` on a column of seven rows: the five rows of the highest keys and of the
/// lowest.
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
        sorted(integer_values(&frame, top)),
        [Some(3), Some(4), Some(5), Some(6), Some(7)]
    );
    let bottom = method("Expr.bottom_k_by", col("x"), &by).unwrap();
    assert_eq!(
        sorted(integer_values(&frame, bottom)),
        [Some(1), Some(2), Some(3), Some(4), Some(5)]
    );
}

/// Python takes a list of keys and a Boolean for each: the keys `b1` and `b2` of six rows rank them
/// by `b1` first, and `b2` breaks the ties. The values are what Python Polars 2.2.0 gives of
/// `top_k_by(["b1", "b2"], k, reverse=...)` and `bottom_k_by`, for each Boolean that is one Boolean
/// or a list of two, so that each key's Boolean changes what is given: with one row asked for,
/// `[false, false]` gives 50 and `[true, false]` 10, `[false, true]` 60 and `[true, true]` 20, and
/// the lowest are 20, 60, 10 and 50. One Boolean is the Boolean of every key.
#[test]
fn top_k_by_and_bottom_k_by_rank_by_a_list_of_keys_each_with_its_boolean() {
    let frame = df!(
        "x" => [10_i64, 20, 30, 40, 50, 60],
        "b1" => [1_i64, 1, 2, 2, 3, 3],
        "b2" => [6_i64, 5, 4, 3, 2, 1],
    )
    .unwrap();
    let keys = || many(vec![expression_arg(col("b1")), expression_arg(col("b2"))]);
    let given = |k: i64, reverse: Option<Argument>| {
        let mut arguments = Arguments::new()
            .with("by", keys())
            .with("k", expression_arg(lit(k)));
        if let Some(reverse) = reverse {
            arguments = arguments.with("reverse", reverse);
        }
        arguments
    };
    let rows = |id: &str, k: i64, reverse: Option<Argument>| {
        let mut found = integer_values(&frame, method(id, col("x"), &given(k, reverse)).unwrap());
        found.sort();
        found
    };
    let pair = |first: bool, second: bool| Some(many(vec![boolean(first), boolean(second)]));
    let one = |id: &str, reverse| rows(id, 1, reverse);
    assert_eq!(one("Expr.top_k_by", None), [Some(50)]);
    assert_eq!(one("Expr.top_k_by", pair(false, false)), [Some(50)]);
    assert_eq!(one("Expr.top_k_by", pair(true, false)), [Some(10)]);
    assert_eq!(one("Expr.top_k_by", pair(false, true)), [Some(60)]);
    assert_eq!(one("Expr.top_k_by", pair(true, true)), [Some(20)]);
    assert_eq!(one("Expr.top_k_by", Some(boolean(true))), [Some(20)]);
    assert_eq!(one("Expr.bottom_k_by", None), [Some(20)]);
    assert_eq!(one("Expr.bottom_k_by", pair(true, false)), [Some(60)]);
    assert_eq!(one("Expr.bottom_k_by", pair(false, true)), [Some(10)]);
    assert_eq!(one("Expr.bottom_k_by", pair(true, true)), [Some(50)]);
    assert_eq!(one("Expr.bottom_k_by", Some(boolean(true))), [Some(50)]);
    assert_eq!(
        rows("Expr.top_k_by", 2, pair(true, false)),
        [Some(10), Some(20)]
    );
    assert_eq!(
        rows("Expr.bottom_k_by", 2, pair(false, true)),
        [Some(10), Some(20)]
    );
    // One key in a list is the key, and a list of one Boolean is its Boolean.
    let alone = Arguments::new()
        .with("by", many(vec![expression_arg(col("b2"))]))
        .with("k", expression_arg(lit(1)))
        .with("reverse", many(vec![boolean(true)]));
    let lowest = integer_values(&frame, method("Expr.top_k_by", col("x"), &alone).unwrap());
    assert_eq!(lowest, [Some(60)]);
}

/// A call given no `by` is no call, and neither is a list of Booleans of another length or with a
/// Boolean that is not set: Python refuses them, so the builder does too. A list of no key is a
/// call, which Python passes on to Polars as it is.
#[test]
fn top_k_by_and_bottom_k_by_refuse_keys_and_booleans_that_do_not_pair() {
    let one = Arguments::new()
        .with("by", expression_arg(col("by")))
        .with("k", expression_arg(lit(1)));
    for id in ["Expr.top_k_by", "Expr.bottom_k_by"] {
        assert!(method(id, col("x"), &one).is_ok(), "{id}");
        let short = one
            .clone()
            .with("reverse", many(vec![boolean(false), boolean(true)]));
        assert!(
            matches!(
                method(id, col("x"), &short),
                Err(BuildError::WrongKind { parameter, .. }) if parameter == "reverse"
            ),
            "{id}: two flags of one key"
        );
        let unset = one
            .clone()
            .with("reverse", many(vec![Argument::Boolean(None)]));
        assert!(
            matches!(
                method(id, col("x"), &unset),
                Err(BuildError::WrongKind { parameter, .. }) if parameter == "reverse"
            ),
            "{id}: a Boolean that is not set"
        );
        assert!(
            matches!(
                method(id, col("x"), &no_arguments()),
                Err(BuildError::Missing { parameter }) if parameter == "by"
            ),
            "{id}: no key"
        );
    }
}

/// The steps `top_k` and `bottom_k` keep the rows of the highest and the lowest keys and every
/// column, as Python Polars 2.2.0 gives of `top_k(3, by=["b1", "b2"], reverse=...)` and `bottom_k`
/// on six rows: `[false, false]` keeps 30, 50 and 60 and `[true, false]` 10, 20 and 30, `[false,
/// true]` 40, 50 and 60 and `[true, true]` 10, 20 and 40, and the lowest are 10, 20 and 40 for
/// `[false, false]`. One Boolean is the Boolean of every key, the schema of the table is kept, and
/// a count of zero keeps no row.
#[test]
fn top_k_and_bottom_k_keep_the_rows_of_the_highest_and_lowest_keys() {
    let frame = df!(
        "x" => [10_i64, 20, 30, 40, 50, 60],
        "b1" => [1_i64, 1, 2, 2, 3, 3],
        "b2" => [6_i64, 5, 4, 3, 2, 1],
    )
    .unwrap();
    let keys = || many(vec![expression_arg(col("b1")), expression_arg(col("b2"))]);
    let kept = |id: &str, k: i64, reverse: Option<Argument>| {
        let mut arguments = Arguments::new()
            .with("k", Argument::Integer(k))
            .with("by", keys());
        if let Some(reverse) = reverse {
            arguments = arguments.with("reverse", reverse);
        }
        let rows = run(step(id, frame.clone().lazy(), &arguments).unwrap());
        assert_eq!(
            rows.get_column_names()
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>(),
            ["x", "b1", "b2"],
            "{id}: every column"
        );
        let mut found = integers(&rows, "x");
        found.sort();
        found
    };
    let pair = |first: bool, second: bool| Some(many(vec![boolean(first), boolean(second)]));
    let rows = |values: [i64; 3]| values.map(Some);
    assert_eq!(kept("LazyFrame.top_k", 3, None), rows([30, 50, 60]));
    assert_eq!(
        kept("LazyFrame.top_k", 3, pair(false, false)),
        rows([30, 50, 60])
    );
    assert_eq!(
        kept("LazyFrame.top_k", 3, pair(true, false)),
        rows([10, 20, 30])
    );
    assert_eq!(
        kept("LazyFrame.top_k", 3, pair(false, true)),
        rows([40, 50, 60])
    );
    assert_eq!(
        kept("LazyFrame.top_k", 3, pair(true, true)),
        rows([10, 20, 40])
    );
    assert_eq!(
        kept("LazyFrame.top_k", 3, Some(boolean(true))),
        rows([10, 20, 40])
    );
    assert_eq!(kept("LazyFrame.bottom_k", 3, None), rows([10, 20, 40]));
    assert_eq!(
        kept("LazyFrame.bottom_k", 3, pair(true, false)),
        rows([40, 50, 60])
    );
    assert_eq!(
        kept("LazyFrame.bottom_k", 3, pair(false, true)),
        rows([10, 20, 30])
    );
    assert_eq!(
        kept("LazyFrame.bottom_k", 3, pair(true, true)),
        rows([30, 50, 60])
    );
    assert_eq!(
        kept("LazyFrame.bottom_k", 3, Some(boolean(true))),
        rows([30, 50, 60])
    );
    assert_eq!(kept("LazyFrame.top_k", 1, pair(true, true)), [Some(20)]);
    assert_eq!(kept("LazyFrame.bottom_k", 1, pair(true, true)), [Some(50)]);
    assert_eq!(kept("LazyFrame.top_k", 0, None), []);
    assert_eq!(kept("LazyFrame.bottom_k", 0, None), []);
}

/// A list of no key is a call that Python passes on as it is: the steps keep the first rows of the
/// table in its order, as Python Polars 2.2.0 gives of `top_k(2, by=[])` and `bottom_k(2, by=[])`
/// of the rows 10, 20 and 30 (10 and 20, in both engines), and the ranking methods of an expression
/// build the call, which Polars panics on where it runs rows (a Polars bug candidate, #292), so it
/// is not run.
#[test]
fn a_list_of_no_key_is_built_as_python_passes_it_on() {
    let none = || many(vec![]);
    let frame = || df!("x" => [10_i64, 20, 30]).unwrap().lazy();
    for id in ["LazyFrame.top_k", "LazyFrame.bottom_k"] {
        let arguments = Arguments::new()
            .with("k", Argument::Integer(2))
            .with("by", none());
        let rows = run(step(id, frame(), &arguments).unwrap());
        assert_eq!(integers(&rows, "x"), [Some(10), Some(20)], "{id}");
    }
    for id in ["Expr.top_k_by", "Expr.bottom_k_by"] {
        let arguments = Arguments::new()
            .with("by", none())
            .with("k", expression_arg(lit(2)));
        assert!(method(id, col("x"), &arguments).is_ok(), "{id}");
    }
}

/// A step that is given no count or no key is no step, nor is one whose Booleans do not pair with
/// its keys, or whose count is not a count: Python refuses each, so the builder does too.
#[test]
fn top_k_and_bottom_k_refuse_what_python_refuses() {
    let frame = || df!("x" => [1_i64, 2], "b" => [2_i64, 1]).unwrap().lazy();
    let integer_call = || {
        Arguments::new()
            .with("k", Argument::Integer(1))
            .with("by", many(vec![expression_arg(col("b"))]))
    };
    for id in ["LazyFrame.top_k", "LazyFrame.bottom_k"] {
        assert!(step(id, frame(), &integer_call()).is_ok(), "{id}");
        let no_k = Arguments::new().with("by", many(vec![expression_arg(col("b"))]));
        assert!(
            matches!(
                step(id, frame(), &no_k),
                Err(BuildError::Missing { parameter }) if parameter == "k"
            ),
            "{id}: no count"
        );
        let no_by = Arguments::new().with("k", Argument::Integer(1));
        assert!(
            matches!(
                step(id, frame(), &no_by),
                Err(BuildError::Missing { parameter }) if parameter == "by"
            ),
            "{id}: no key"
        );
        let long = integer_call().with("reverse", many(vec![boolean(true), boolean(false)]));
        assert!(
            matches!(
                step(id, frame(), &long),
                Err(BuildError::WrongKind { parameter, .. }) if parameter == "reverse"
            ),
            "{id}: two flags of one key"
        );
        let unset = integer_call().with("reverse", many(vec![Argument::Boolean(None)]));
        assert!(
            matches!(
                step(id, frame(), &unset),
                Err(BuildError::WrongKind { parameter, .. }) if parameter == "reverse"
            ),
            "{id}: a Boolean that is not set"
        );
        let negative = Arguments::new()
            .with("k", Argument::Integer(-1))
            .with("by", many(vec![expression_arg(col("b"))]));
        assert!(
            step(id, frame(), &negative).is_err(),
            "{id}: a negative count"
        );
    }
}

/// The dot product of 1, 2, 3 and 4, 5, 6 is 4 + 10 + 18, which is 32 and is what Python Polars
/// 2.2.0 gives of `dot`. The products are of the dtype of the values and the sum is of 64 bits: 100
/// times 100 in 8 bits wraps to 16, so two of them add up to 32 and not to 20000, which Python
/// Polars 2.2.0 gives too. An integer and a float give a float, 11.0 for 1, 2, 3 and 0.5, 1.5, 2.5.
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
    assert_eq!(integer_values(&frame, product), [Some(32)]);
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
    assert_eq!(integer_values(&narrow, wide), [Some(32)]);
    let missing = method("Expr.dot", col("x"), &no_arguments());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "other"
    ));
}

/// The index of the first row that holds the value: 20 is at 1 in 10, 20, 30, 20, a value that is
/// not there has none, and a null is looked for as a value, so the first null of 1, null, 3, null
/// is at 1.
#[test]
fn index_of_gives_the_index_of_the_first_row_that_holds_the_value() {
    let frame = df!(
        "x" => [10_i64, 20, 30, 20],
        "n" => [Some(1_i64), None, Some(3), None],
    )
    .unwrap();
    let element = |value: Expr| given("element", expression_arg(value));
    let of = |receiver: &str, value: Expr| {
        indices(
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
    let missing = method("Expr.index_of", col("x"), &no_arguments());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "element"
    ));
}

/// A column is empty where the table has no rows, which is an empty table, and a column of nulls
/// is not empty unless the nulls are told not to count: as Python Polars 2.2.0 gives, a column of
/// two nulls is not empty and is where `ignore_nulls` is set, and a column of integers is empty in
/// neither case.
#[test]
fn is_empty_says_whether_a_column_has_no_rows_and_no_values_where_asked() {
    let full = df!("x" => [10_i64, 20]).unwrap();
    let none_at_all = full.head(Some(0));
    let nulls = df!("x" => [None::<i64>, None]).unwrap();
    let said = |frame: &DataFrame, ignore_nulls: Option<bool>| {
        let arguments = ignore_nulls
            .map(|set| given("ignore_nulls", boolean(set)))
            .unwrap_or_default();
        booleans(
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
/// of an integer of 8 bits, 0 and 65535 of one of 16 bits with no sign, the infinities of a float,
/// and for a date the least and the greatest of the integers of 32 bits it counts days as, which it
/// gives as those and not as a date.
#[test]
fn lower_bound_and_upper_bound_give_the_least_and_the_greatest_value_a_dtype_holds() {
    let frame = df!("x" => [1_i64]).unwrap();
    let literal_with_dtype = |dtype: DataType| {
        frame
            .clone()
            .lazy()
            .select([col("x").cast(dtype).alias("x")])
            .collect()
            .unwrap()
    };
    let bound = |id: &str, dtype: DataType| {
        let frame = literal_with_dtype(dtype);
        let built = method(id, col("x"), &no_arguments()).unwrap();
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
    let datetime = DataType::Datetime(TimeUnit::Microseconds, None);
    assert_eq!(
        bound("Expr.lower_bound", datetime.clone()).0,
        DataType::Int64
    );
    assert_eq!(bound("Expr.upper_bound", datetime).0, DataType::Int64);
}
