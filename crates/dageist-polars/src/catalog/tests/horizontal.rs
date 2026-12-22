//! The eight functions that combine several expressions row by row, built through the catalogue and
//! run on a table of four rows. The expected values are written here by hand: each is arithmetic
//! or what Python Polars 2.2.0 gives of the same table, and the test says which.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, col, df, lit};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, expression_arg, function, many, names, run, string};

/// Four rows, with a null in the rows each column lacks a value:
///
/// | row | a    | b    | f    | p     | q     | s    | t    |
/// | --- | ---- | ---- | ---- | ----- | ----- | ---- | ---- |
/// | 0   | 1    | 10   | 0.5  | true  | true  | "x"  | "1"  |
/// | 1   | null | 20   | null | false | true  | "y"  | null |
/// | 2   | 3    | null | null | null  | false | null | "3"  |
/// | 3   | 4    | 40   | 1.5  | true  | null  | "z"  | "4"  |
fn table() -> DataFrame {
    df!(
        "a" => [Some(1_i64), None, Some(3), Some(4)],
        "b" => [Some(10_i64), Some(20), None, Some(40)],
        "f" => [Some(0.5_f64), None, None, Some(1.5)],
        "p" => [Some(true), Some(false), None, Some(true)],
        "q" => [Some(true), Some(true), Some(false), None],
        "s" => [Some("x"), Some("y"), None, Some("z")],
        "t" => [Some("1"), None, Some("3"), Some("4")],
    )
    .unwrap()
}

/// The values of what the function `id` makes of the expressions `arguments`, as the column `out`.
fn selected(arguments: &Arguments, id: &str) -> DataFrame {
    let built = function(id, arguments).unwrap();
    run(table().lazy().select([built.alias("out")]))
}

fn integer_values(arguments: &Arguments, id: &str) -> Vec<Option<i64>> {
    selected(arguments, id)
        .column("out")
        .unwrap()
        .i64()
        .unwrap()
        .iter()
        .collect()
}

fn floats(arguments: &Arguments, id: &str) -> Vec<Option<f64>> {
    selected(arguments, id)
        .column("out")
        .unwrap()
        .f64()
        .unwrap()
        .iter()
        .collect()
}

fn booleans(arguments: &Arguments, id: &str) -> Vec<Option<bool>> {
    selected(arguments, id)
        .column("out")
        .unwrap()
        .bool()
        .unwrap()
        .iter()
        .collect()
}

fn strings(arguments: &Arguments, id: &str) -> Vec<Option<String>> {
    selected(arguments, id)
        .column("out")
        .unwrap()
        .str()
        .unwrap()
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

/// The columns `names` as the expressions of a call that takes them all as `*exprs`.
fn starred(names: &[&str]) -> Arguments {
    Arguments::new().with(
        "exprs",
        many(
            names
                .iter()
                .map(|name| expression_arg(col(*name)))
                .collect(),
        ),
    )
}

/// The expressions `exprs` as the expressions of a call that takes them all as `*exprs`.
fn starred_of(exprs: Vec<Expr>) -> Arguments {
    Arguments::new().with(
        "exprs",
        many(exprs.into_iter().map(expression_arg).collect()),
    )
}

/// The first column as `exprs` and the rest as `more_exprs`, as `coalesce` and `concat_str` take
/// them.
fn first_and_more(first: Expr, more: Vec<Expr>) -> Arguments {
    Arguments::new().with("exprs", expression_arg(first)).with(
        "more_exprs",
        many(more.into_iter().map(expression_arg).collect()),
    )
}

/// Kleene logic: a row is false where any value is false, null where none is false and one is null,
/// and true where all are true. `pl.all_horizontal("p", "q")` gives these four rows in Python
/// Polars 2.2.0, and `any_horizontal` the dual: true where any is true.
#[test]
fn all_and_any_read_a_null_as_unknown() {
    let arguments = starred(&["p", "q"]);
    assert_eq!(
        booleans(&arguments, "polars.all_horizontal"),
        [Some(true), Some(false), Some(false), None]
    );
    assert_eq!(
        booleans(&arguments, "polars.any_horizontal"),
        [Some(true), Some(true), None, Some(true)]
    );
}

/// A comparison is an expression like a column, and one expression alone is what it is: the rows of
/// `a > 1` of the table, whose first row is false and second null.
#[test]
fn all_of_one_expression_is_that_expression() {
    let arguments = starred_of(vec![col("a").gt(lit(1))]);
    assert_eq!(
        booleans(&arguments, "polars.all_horizontal"),
        [Some(false), None, Some(true), Some(true)]
    );
}

/// The least and the greatest of each row skip a null, and give a null only where every value is
/// one: `a` and `b` of the second row are null and 20, so both are 20.
#[test]
fn min_and_max_skip_a_null() {
    let arguments = starred(&["a", "b"]);
    assert_eq!(
        integer_values(&arguments, "polars.min_horizontal"),
        [Some(1), Some(20), Some(3), Some(4)]
    );
    assert_eq!(
        integer_values(&arguments, "polars.max_horizontal"),
        [Some(10), Some(20), Some(3), Some(40)]
    );
}

/// An integer beside a float is a float: the least of `a` and `f` is 0.5 where `f` is below
/// `a`, and a null where both are, as the second row has.
#[test]
fn min_of_an_integer_and_a_float_is_a_float() {
    let arguments = starred(&["a", "f"]);
    assert_eq!(
        floats(&arguments, "polars.min_horizontal"),
        [Some(0.5), None, Some(3.0), Some(1.5)]
    );
}

/// The sum of a row skips a null by default, which is a Boolean `ignore_nulls` of true, and gives a
/// null where it is false and a value is null. A row of only nulls sums to 0 when they are skipped.
#[test]
fn sum_skips_a_null_unless_it_is_told_not_to() {
    let arguments = starred(&["a", "b"]);
    assert_eq!(
        integer_values(&arguments, "polars.sum_horizontal"),
        [Some(11), Some(20), Some(3), Some(44)]
    );
    let strict = starred(&["a", "b"]).with("ignore_nulls", boolean(false));
    assert_eq!(
        integer_values(&strict, "polars.sum_horizontal"),
        [Some(11), None, None, Some(44)]
    );
    let of_one = starred(&["a"]);
    assert_eq!(
        integer_values(&of_one, "polars.sum_horizontal"),
        [Some(1), Some(0), Some(3), Some(4)]
    );
}

/// An integer and a float sum to a float, 1 + 0.5 in the first row, and 3 where only one value is
/// not null.
#[test]
fn sum_of_an_integer_and_a_float_is_a_float() {
    let arguments = starred(&["a", "f"]);
    assert_eq!(
        floats(&arguments, "polars.sum_horizontal"),
        [Some(1.5), Some(0.0), Some(3.0), Some(5.5)]
    );
}

/// The mean of a row is the sum over the count of the values it has: 5.5 is (1 + 10) / 2, and 20 is
/// the mean of the one value the second row has. With `ignore_nulls` false the rows that have a
/// null give a null, and the others are the same.
#[test]
fn mean_is_over_the_values_a_row_has_unless_a_null_is_not_skipped() {
    let arguments = starred(&["a", "b"]);
    assert_eq!(
        floats(&arguments, "polars.mean_horizontal"),
        [Some(5.5), Some(20.0), Some(3.0), Some(22.0)]
    );
    let strict = starred(&["a", "b"]).with("ignore_nulls", boolean(false));
    assert_eq!(
        floats(&strict, "polars.mean_horizontal"),
        [Some(5.5), None, None, Some(22.0)]
    );
}

/// Three expressions are taken together: the mean of `a`, `f` and `b` in the first row is
/// (1 + 0.5 + 10) / 3, and the sum with no null skipped is null where any of the three is.
#[test]
fn a_call_of_three_expressions_takes_all_of_them() {
    let arguments = starred(&["a", "f", "b"]);
    let mean = floats(&arguments, "polars.mean_horizontal");
    assert!((mean[0].unwrap() - 11.5 / 3.0).abs() < 1e-12);
    assert_eq!(mean[2], Some(3.0));
    let strict = starred(&["a", "b", "f"]).with("ignore_nulls", boolean(false));
    assert_eq!(
        floats(&strict, "polars.sum_horizontal"),
        [Some(11.5), None, None, Some(45.5)]
    );
}

/// The first value of a row that is not null, taking `exprs` first and `more_exprs` after it in the
/// order they are written: `a` before `b` gives `a` where it has a value, and `b` before `a` the
/// other way about.
#[test]
fn coalesce_gives_the_first_value_that_is_not_null_in_the_order_written() {
    let a_then_b = first_and_more(col("a"), vec![col("b")]);
    assert_eq!(
        integer_values(&a_then_b, "polars.coalesce"),
        [Some(1), Some(20), Some(3), Some(4)]
    );
    let b_then_a = first_and_more(col("b"), vec![col("a")]);
    assert_eq!(
        integer_values(&b_then_a, "polars.coalesce"),
        [Some(10), Some(20), Some(3), Some(40)]
    );
}

/// An integer and a float have a float as their supertype, and a last value that is a literal fills
/// the row where all the others are null: the second row is -1.
#[test]
fn coalesce_coerces_its_values_in_one_dtype_and_ends_on_a_literal() {
    let arguments = first_and_more(col("a"), vec![col("f"), lit(-1)]);
    assert_eq!(
        floats(&arguments, "polars.coalesce"),
        [Some(1.0), Some(-1.0), Some(3.0), Some(4.0)]
    );
}

/// The strings are joined with the separator, which is empty by default, and a row is null where
/// a string is: `s` and `t` of the first row are "x" and "1".
#[test]
fn concat_str_joins_the_strings_and_gives_null_where_one_is() {
    let arguments = first_and_more(col("s"), vec![col("t")]);
    assert_eq!(
        strings(&arguments, "polars.concat_str"),
        [Some("x1".to_owned()), None, None, Some("z4".to_owned())]
    );
    let separated = first_and_more(col("s"), vec![col("t")]).with("separator", string(", "));
    assert_eq!(
        strings(&separated, "polars.concat_str"),
        [Some("x, 1".to_owned()), None, None, Some("z, 4".to_owned())]
    );
}

/// With `ignore_nulls` a null is left out with its separator: the second row is "y" and the third
/// "3", where a string is the only one the row has.
#[test]
fn concat_str_can_leave_a_null_out() {
    let arguments = first_and_more(col("s"), vec![col("t")])
        .with("separator", string("-"))
        .with("ignore_nulls", boolean(true));
    assert_eq!(
        strings(&arguments, "polars.concat_str"),
        [
            Some("x-1".to_owned()),
            Some("y".to_owned()),
            Some("3".to_owned()),
            Some("z-4".to_owned())
        ]
    );
}

/// An integer is cast to the string it writes, as Python's `concat_str("a", "s")` does: "1x".
#[test]
fn concat_str_casts_an_integer_to_a_string() {
    let arguments = first_and_more(col("a"), vec![col("s")]);
    assert_eq!(
        strings(&arguments, "polars.concat_str"),
        [Some("1x".to_owned()), None, None, Some("4z".to_owned())]
    );
}

/// What the function makes is named as the first expression it is given, as Python Polars 2.2.0
/// names `pl.sum_horizontal("b", "a")` `b`, and `pl.coalesce("a", "b")` and `concat_str("s", "t")`
/// `a` and `s`.
#[test]
fn what_is_made_is_named_as_the_first_expression() {
    let frame = |expression: Expr| table().lazy().select([expression]);
    let sum = function("polars.sum_horizontal", &starred(&["b", "a"])).unwrap();
    assert_eq!(names(frame(sum)), ["b"]);
    let coalesced = function("polars.coalesce", &first_and_more(col("a"), vec![col("b")])).unwrap();
    assert_eq!(names(frame(coalesced)), ["a"]);
    let joined = function(
        "polars.concat_str",
        &first_and_more(col("s"), vec![col("t")]),
    )
    .unwrap();
    assert_eq!(names(frame(joined)), ["s"]);
}

/// What Polars resolves for each: a Boolean for the two that say whether, the supertype of the
/// values for the least, the greatest and the sum, a float for the mean and a string for the join.
#[test]
fn each_function_gives_the_dtype_polars_plans() {
    let schema = |id: &str, arguments: &Arguments| {
        let built = function(id, arguments).unwrap();
        super::build::schema(table().lazy().select([built.alias("out")]))
            .get("out")
            .unwrap()
            .clone()
    };
    assert_eq!(
        schema("polars.all_horizontal", &starred(&["p", "q"])),
        DataType::Boolean
    );
    assert_eq!(
        schema("polars.any_horizontal", &starred(&["p", "q"])),
        DataType::Boolean
    );
    assert_eq!(
        schema("polars.min_horizontal", &starred(&["a", "f"])),
        DataType::Float64
    );
    assert_eq!(
        schema("polars.max_horizontal", &starred(&["a", "b"])),
        DataType::Int64
    );
    assert_eq!(
        schema("polars.sum_horizontal", &starred(&["a", "b"])),
        DataType::Int64
    );
    assert_eq!(
        schema("polars.mean_horizontal", &starred(&["a", "b"])),
        DataType::Float64
    );
    assert_eq!(
        schema(
            "polars.concat_str",
            &first_and_more(col("a"), vec![col("s")])
        ),
        DataType::String
    );
}

/// A call of no expression is refused as Polars refuses it, whatever the values, before the
/// engine is asked, naming the parameter that was not given.
#[test]
fn a_call_of_no_expression_is_refused() {
    for id in [
        "polars.all_horizontal",
        "polars.any_horizontal",
        "polars.min_horizontal",
        "polars.max_horizontal",
        "polars.sum_horizontal",
        "polars.mean_horizontal",
    ] {
        let refused = function(id, &Arguments::new().with("exprs", many(Vec::new())));
        assert!(
            matches!(&refused, Err(BuildError::Missing { parameter }) if parameter == "exprs"),
            "{id}: {refused:?}"
        );
        assert!(
            matches!(
                function(id, &Arguments::new()),
                Err(BuildError::Missing { .. })
            ),
            "{id}"
        );
    }
}

/// The first expression of `coalesce` and `concat_str` is required, as Python's `exprs` is.
#[test]
fn coalesce_and_concat_str_require_their_first_expression() {
    for id in ["polars.coalesce", "polars.concat_str"] {
        let refused = function(id, &Arguments::new());
        assert!(
            matches!(&refused, Err(BuildError::Missing { parameter }) if parameter == "exprs"),
            "{id}: {refused:?}"
        );
    }
    // Python's own default of a separator is the empty string.
    let argument: Argument = expression_arg(col("s"));
    let alone = Arguments::new().with("exprs", argument);
    assert_eq!(
        strings(&alone, "polars.concat_str"),
        [
            Some("x".to_owned()),
            Some("y".to_owned()),
            None,
            Some("z".to_owned())
        ]
    );
}

/// A step makes a query plan, so `coalesce` told to be eager is refused as the other functions
/// that take the Boolean are, and the same call without it builds.
#[test]
fn coalesce_is_refused_when_it_is_told_to_be_eager() {
    let lazy = first_and_more(col("a"), vec![col("b")]);
    assert!(function("polars.coalesce", &lazy).is_ok());
    let eager = lazy.with("eager", boolean(true));
    let refused = function("polars.coalesce", &eager).expect_err("an eager coalesce is refused");
    assert!(
        refused
            .to_string()
            .contains("`eager=True` gives a `Series`"),
        "{refused}"
    );
}
