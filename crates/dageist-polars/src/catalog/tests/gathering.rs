//! The seven functions that count the rows, gather expressions into a list or an array, write a
//! string from them, and give the indices where a condition holds or the order the rows would
//! take, built through the catalogue and executed on a table of four rows. The expected values are
//! written here by hand: each is what Python Polars 2.2.0 gives of the same table.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, col, df, lit};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, expression_arg, function, many, run, schema, string};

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

fn selected(id: &str, arguments: &Arguments) -> DataFrame {
    let built = function(id, arguments).unwrap();
    run(table().lazy().select([built.alias("out")]))
}

/// The dtype Polars plans for what the function `id` makes of `arguments`, read without data.
fn resolved_dtype(id: &str, arguments: &Arguments) -> DataType {
    let built = function(id, arguments).unwrap();
    let schema = schema(table().lazy().select([built.alias("out")]));
    schema.get("out").unwrap().clone()
}

fn uint32_values(id: &str, arguments: &Arguments) -> Vec<Option<u32>> {
    selected(id, arguments)
        .column("out")
        .unwrap()
        .u32()
        .unwrap()
        .iter()
        .collect()
}

fn strings(arguments: &Arguments) -> Vec<Option<String>> {
    selected("polars.format", arguments)
        .column("out")
        .unwrap()
        .str()
        .unwrap()
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

/// The first column as `exprs` and the rest as `more_exprs`.
fn first_and_more(names: &[&str]) -> Arguments {
    Arguments::new()
        .with("exprs", expression_arg(col(names[0])))
        .with(
            "more_exprs",
            many(
                names[1..]
                    .iter()
                    .map(|name| expression_arg(col(*name)))
                    .collect(),
            ),
        )
}

/// The rows of a list column as integers, a null of the list being `None`.
fn integer_lists(frame: &DataFrame) -> Vec<Vec<Option<i64>>> {
    frame
        .column("out")
        .unwrap()
        .as_materialized_series()
        .list()
        .unwrap()
        .amortized_iter()
        .map(|row| row.unwrap().as_ref().i64().unwrap().iter().collect())
        .collect()
}

/// An array column's rows as integers: Polars reads an array through its list.
fn integer_arrays(frame: &DataFrame) -> Vec<Vec<Option<i64>>> {
    let lists = frame
        .clone()
        .lazy()
        .select([col("out").cast(DataType::List(Box::new(DataType::Int64)))]);
    integer_lists(&run(lists))
}

/// `pl.len()` is the four rows of the table as a scalar of the index dtype, `UInt32`.
#[test]
fn len_is_the_row_count_as_a_scalar_of_the_index_dtype() {
    let none = Arguments::new();
    assert_eq!(resolved_dtype("polars.len", &none), DataType::UInt32);
    assert_eq!(uint32_values("polars.len", &none), [Some(4)]);
}

/// Python gives `[[1, 10], [None, 20], [3, None], [4, 40]]` for `pl.concat_list("a", "b")`, a list
/// whose elements keep a null; one expression alone is a list of one.
#[test]
fn concat_list_gathers_each_row_into_a_list() {
    let both = selected("polars.concat_list", &first_and_more(&["a", "b"]));
    assert_eq!(
        integer_lists(&both),
        [
            vec![Some(1), Some(10)],
            vec![None, Some(20)],
            vec![Some(3), None],
            vec![Some(4), Some(40)],
        ]
    );
    let alone = selected("polars.concat_list", &first_and_more(&["a"]));
    assert_eq!(
        integer_lists(&alone),
        [vec![Some(1)], vec![None], vec![Some(3)], vec![Some(4)]]
    );
}

/// An integer and a float have the supertype `Float64` in the `List`, as Python's `List(Float64)`
/// does.
#[test]
fn concat_list_coerces_to_the_supertype_of_its_elements() {
    assert_eq!(
        resolved_dtype("polars.concat_list", &first_and_more(&["a", "f"])),
        DataType::List(Box::new(DataType::Float64))
    );
    assert_eq!(
        resolved_dtype("polars.concat_list", &first_and_more(&["a", "b"])),
        DataType::List(Box::new(DataType::Int64))
    );
}

/// Python gives `[[1, 10, 1], [None, 20, None], [3, None, 3], [4, 40, 4]]` for
/// `pl.list("a", "b", "a")`, each value one element in the order of the expressions.
#[test]
fn list_collects_each_value_of_a_row_as_one_element() {
    let three = selected("polars.list", &first_and_more(&["a", "b", "a"]));
    assert_eq!(
        integer_lists(&three),
        [
            vec![Some(1), Some(10), Some(1)],
            vec![None, Some(20), None],
            vec![Some(3), None, Some(3)],
            vec![Some(4), Some(40), Some(4)],
        ]
    );
}

/// Python gives `[[[1, 10], [1]], [[None, 20], [None]], [[3, None], [3]], [[4, 40], [4]]]`, of
/// `List(List(Int64))`, for `pl.list(pl.concat_list("a", "b"), pl.concat_list("a"))`: a list is one
/// element and is not extended, where `concat_list` extends it.
#[test]
fn list_keeps_each_list_as_one_element() {
    let pair = function("polars.concat_list", &first_and_more(&["a", "b"])).unwrap();
    let one = function("polars.concat_list", &first_and_more(&["a"])).unwrap();
    let both = Arguments::new()
        .with("exprs", expression_arg(pair))
        .with("more_exprs", many(vec![expression_arg(one)]));
    assert_eq!(
        resolved_dtype("polars.list", &both),
        DataType::List(Box::new(DataType::List(Box::new(DataType::Int64))))
    );
    let rows: Vec<Vec<Vec<Option<i64>>>> = selected("polars.list", &both)
        .column("out")
        .unwrap()
        .as_materialized_series()
        .list()
        .unwrap()
        .amortized_iter()
        .map(|row| {
            row.unwrap()
                .as_ref()
                .list()
                .unwrap()
                .amortized_iter()
                .map(|inner| inner.unwrap().as_ref().i64().unwrap().iter().collect())
                .collect()
        })
        .collect();
    assert_eq!(
        rows,
        [
            vec![vec![Some(1), Some(10)], vec![Some(1)]],
            vec![vec![None, Some(20)], vec![None]],
            vec![vec![Some(3), None], vec![Some(3)]],
            vec![vec![Some(4), Some(40)], vec![Some(4)]],
        ]
    );
}

/// Python gives `Array(Int64, shape=(3,))` for `pl.concat_arr("a", "b", "a")`: the width is the
/// number of expressions, and every row holds the three values.
#[test]
fn concat_arr_gathers_each_row_into_an_array_as_wide_as_its_expressions() {
    let three = first_and_more(&["a", "b", "a"]);
    assert_eq!(
        resolved_dtype("polars.concat_arr", &three),
        DataType::Array(Box::new(DataType::Int64), 3)
    );
    assert_eq!(
        integer_arrays(&selected("polars.concat_arr", &three)),
        [
            vec![Some(1), Some(10), Some(1)],
            vec![None, Some(20), None],
            vec![Some(3), None, Some(3)],
            vec![Some(4), Some(40), Some(4)],
        ]
    );
}

/// An array holds one dtype: Polars refuses an integer beside a float at schema resolution, where
/// `concat_list` casts to the supertype.
#[test]
fn concat_arr_refuses_elements_of_two_dtypes() {
    let built = function("polars.concat_arr", &first_and_more(&["a", "f"])).unwrap();
    crate::startup::ensure();
    let mut frame = table().lazy().select([built]);
    assert!(frame.collect_schema().is_err());
}

/// Python gives `['x-1', None, None, 'z-4']` for `pl.format("{}-{}", "s", "t")`: a null argument
/// makes a null string, not a gap in it.
#[test]
fn format_fills_each_placeholder_with_its_expression_and_a_null_makes_a_null() {
    let arguments = Arguments::new().with("f_string", string("{}-{}")).with(
        "args",
        many(vec![expression_arg(col("s")), expression_arg(col("t"))]),
    );
    assert_eq!(
        strings(&arguments),
        [Some("x-1".to_owned()), None, None, Some("z-4".to_owned())]
    );
}

/// An integer is written as its digits, as Python's `['[1]', None, '[3]', '[4]']`; a doubled
/// brace is one brace of the string and takes no expression.
#[test]
fn format_writes_integers_as_digits_and_a_doubled_brace_as_one() {
    let integers = Arguments::new()
        .with("f_string", string("[{}]"))
        .with("args", many(vec![expression_arg(col("a"))]));
    assert_eq!(
        strings(&integers),
        [
            Some("[1]".to_owned()),
            None,
            Some("[3]".to_owned()),
            Some("[4]".to_owned())
        ]
    );
    let braces = Arguments::new()
        .with("f_string", string("{{}}={}"))
        .with("args", many(vec![expression_arg(col("s"))]));
    assert_eq!(
        strings(&braces),
        [
            Some("{}=x".to_owned()),
            Some("{}=y".to_owned()),
            None,
            Some("{}=z".to_owned())
        ]
    );
}

/// Python refuses `pl.format("{}{}", "s")` with "too few arguments given for format string": the
/// call is refused as it is built, before any table is asked.
#[test]
fn format_refuses_a_count_of_placeholders_that_is_not_the_count_of_expressions() {
    let too_few = Arguments::new()
        .with("f_string", string("{}{}"))
        .with("args", many(vec![expression_arg(col("s"))]));
    assert!(matches!(
        function("polars.format", &too_few),
        Err(BuildError::Rejected(_))
    ));
    let too_many = Arguments::new().with("f_string", string("{}")).with(
        "args",
        many(vec![expression_arg(col("s")), expression_arg(col("t"))]),
    );
    assert!(function("polars.format", &too_many).is_err());
}

/// Python gives `[0, 3]` for `pl.arg_where(pl.col("p"))` and `[2, 3]` for the rows where `a > 1`: a
/// null condition is not true.
#[test]
fn arg_where_gives_the_indices_where_the_condition_is_true() {
    let booleans = Arguments::new().with("condition", expression_arg(col("p")));
    assert_eq!(
        uint32_values("polars.arg_where", &booleans),
        [Some(0), Some(3)]
    );
    let greater = Arguments::new().with("condition", expression_arg(col("a").gt(lit(1))));
    assert_eq!(
        uint32_values("polars.arg_where", &greater),
        [Some(2), Some(3)]
    );
    assert_eq!(
        resolved_dtype("polars.arg_where", &greater),
        DataType::UInt32
    );
}

/// Python refuses `eager=True` of an expression; a step is always lazy, so `eager` is refused.
#[test]
fn arg_where_refuses_eager() {
    let eager = Arguments::new()
        .with("condition", expression_arg(col("p")))
        .with("eager", boolean(true));
    assert!(function("polars.arg_where", &eager).is_err());
    let lazy = Arguments::new()
        .with("condition", expression_arg(col("p")))
        .with("eager", boolean(false));
    assert!(function("polars.arg_where", &lazy).is_ok());
}

fn sorted(names: &[&str], booleans: &[(&'static str, bool)]) -> Vec<Option<u32>> {
    let mut arguments = first_and_more(names);
    for (name, value) in booleans {
        arguments = arguments.with(name, boolean(*value));
    }
    uint32_values("polars.arg_sort_by", &arguments)
}

/// Python gives `[1, 0, 2, 3]` for `pl.arg_sort_by("a")`: the null row first, then the others by
/// value. The Booleans move the null and reverse the order: `[1, 3, 2, 0]` descending, `[0, 2, 3,
/// 1]` with nulls last and `[3, 2, 0, 1]` with both.
#[test]
fn arg_sort_by_gives_the_index_each_row_takes() {
    assert_eq!(sorted(&["a"], &[]), [Some(1), Some(0), Some(2), Some(3)]);
    assert_eq!(
        sorted(&["a"], &[("descending", true)]),
        [Some(1), Some(3), Some(2), Some(0)]
    );
    assert_eq!(
        sorted(&["a"], &[("nulls_last", true)]),
        [Some(0), Some(2), Some(3), Some(1)]
    );
    assert_eq!(
        sorted(&["a"], &[("descending", true), ("nulls_last", true)]),
        [Some(3), Some(2), Some(0), Some(1)]
    );
}

/// The second expression breaks the ties of the first, and one Boolean applies to every
/// expression: Python gives `[3, 2, 0, 1]` for `pl.arg_sort_by("q", "b")` and `[3, 1, 0, 2]`
/// descending.
#[test]
fn arg_sort_by_breaks_a_tie_with_the_next_expression_under_the_same_boolean() {
    assert_eq!(
        sorted(&["q", "b"], &[]),
        [Some(3), Some(2), Some(0), Some(1)]
    );
    assert_eq!(
        sorted(&["q", "b"], &[("descending", true)]),
        [Some(3), Some(1), Some(0), Some(2)]
    );
}

/// A list of Booleans gives one Boolean to each expression, as Python gives for
/// `pl.arg_sort_by("q", "b", descending=[...])` on the table: the first key's Boolean moves the
/// rows of `q` and the second's the ties of `b`, so `[true, false]` is `[3, 0, 1, 2]` and `[false,
/// true]` is `[3, 2, 1, 0]`, where `[false, false]` is `[3, 2, 0, 1]`. A list with one Boolean for
/// each is what one Boolean is, which is the Boolean of every expression.
#[test]
fn arg_sort_by_gives_each_expression_its_own_descending_boolean() {
    let with = |name: &'static str, booleans: Argument| {
        uint32_values(
            "polars.arg_sort_by",
            &first_and_more(&["q", "b"]).with(name, booleans),
        )
    };
    let pair = |first: bool, second: bool| many(vec![boolean(first), boolean(second)]);
    assert_eq!(
        with("descending", pair(false, false)),
        [Some(3), Some(2), Some(0), Some(1)]
    );
    assert_eq!(
        with("descending", pair(true, false)),
        [Some(3), Some(0), Some(1), Some(2)]
    );
    assert_eq!(
        with("descending", pair(false, true)),
        [Some(3), Some(2), Some(1), Some(0)]
    );
    assert_eq!(
        with("descending", pair(true, true)),
        [Some(3), Some(1), Some(0), Some(2)]
    );
    assert_eq!(
        with("descending", boolean(true)),
        with("descending", pair(true, true))
    );
}

/// The same of `nulls_last`: on rows whose first key ties and whose second key has a null, `[false,
/// true]` puts that null last, `[2, 1, 0, 3]`, where `[false, false]` and `[true, false]` put it
/// first, `[0, 2, 1, 3]`, as Python gives; and the Boolean of the first key moves its null, `[2, 0,
/// 1, 3]` of `[true, false]` on the table.
#[test]
fn arg_sort_by_gives_each_expression_its_own_nulls_last_boolean() {
    let frame =
        df!("k1" => [1_i64, 1, 1, 2], "k2" => [None, Some(5_i64), Some(3), Some(0)]).unwrap();
    let ranked = |booleans: Argument| {
        let built = function(
            "polars.arg_sort_by",
            &first_and_more(&["k1", "k2"]).with("nulls_last", booleans),
        )
        .unwrap();
        run(frame.clone().lazy().select([built.alias("out")]))
            .column("out")
            .unwrap()
            .u32()
            .unwrap()
            .iter()
            .collect::<Vec<_>>()
    };
    let pair = |first: bool, second: bool| many(vec![boolean(first), boolean(second)]);
    assert_eq!(
        ranked(pair(false, false)),
        [Some(0), Some(2), Some(1), Some(3)]
    );
    assert_eq!(
        ranked(pair(false, true)),
        [Some(2), Some(1), Some(0), Some(3)]
    );
    assert_eq!(
        ranked(pair(true, false)),
        [Some(0), Some(2), Some(1), Some(3)]
    );
    assert_eq!(ranked(boolean(true)), ranked(pair(true, true)));
    let by = first_and_more(&["q", "b"]).with("nulls_last", pair(true, false));
    assert_eq!(
        uint32_values("polars.arg_sort_by", &by),
        [Some(2), Some(0), Some(1), Some(3)]
    );
}

/// A list of Booleans of another length, or with a Boolean that is not set, is no call, as in
/// Python.
#[test]
fn arg_sort_by_refuses_booleans_that_do_not_pair_with_its_expressions() {
    for name in ["descending", "nulls_last"] {
        let short = first_and_more(&["q", "b"]).with(name, many(vec![boolean(true)]));
        assert!(
            matches!(
                function("polars.arg_sort_by", &short),
                Err(BuildError::WrongKind { parameter, .. }) if parameter == name
            ),
            "{name}: one Boolean for two expressions"
        );
        let unset = first_and_more(&["q", "b"])
            .with(name, many(vec![boolean(true), Argument::Boolean(None)]));
        assert!(
            matches!(
                function("polars.arg_sort_by", &unset),
                Err(BuildError::WrongKind { parameter, .. }) if parameter == name
            ),
            "{name}: a Boolean that is not set"
        );
    }
}

/// What the builders make are expressions of the table's rows, one value to a row.
#[test]
fn arg_sort_by_is_as_long_as_the_table() {
    let built: Expr = function("polars.arg_sort_by", &first_and_more(&["a"])).unwrap();
    let frame = run(table().lazy().select([built.alias("out")]));
    assert_eq!(frame.height(), 4);
}
