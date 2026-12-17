//! The methods of lists that take another list, built through the catalogue and run on a table of
//! four rows: `list.concat`, `list.gather`, the four `list.set_*` methods and `arr.dot`. The
//! expected values are written here by hand: each is what Python Polars 2.2.0 gives of the same
//! table, with the call written beside the test.
//!
//! The table, a null standing where a row lacks a list:
//!
//! | row | l         | m      | i      | x      | y      | n  |
//! | --- | --------- | ------ | ------ | ------ | ------ | -- |
//! | 0   | [1, 2, 2] | [2, 3] | [0]    | [1, 2] | [1, 1] | 10 |
//! | 1   | [3]       | [3, 4] | [1, 0] | [3, 4] | [2, 2] | 20 |
//! | 2   | null      | [5]    | [0]    | [5, 6] | [3, 3] | 30 |
//! | 3   | []        | null   | [2]    | [7, 8] | [0, 5] | 40 |

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, NamedFrom, Series, col};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, expression_arg, function, many, method, run, schema};

fn lists(name: &str, rows: &[Option<&[i64]>]) -> Series {
    let items: Vec<Option<Series>> = rows
        .iter()
        .map(|row| row.map(|values| Series::new("".into(), values)))
        .collect();
    Series::new(name.into(), items)
}

fn arrays(name: &str, rows: &[&[i64]]) -> Series {
    let rows: Vec<Option<&[i64]>> = rows.iter().map(|row| Some(*row)).collect();
    lists(name, &rows)
        .cast(&DataType::Array(Box::new(DataType::Int64), 2))
        .expect("arrays of two")
}

fn table() -> DataFrame {
    DataFrame::new(
        4,
        vec![
            lists("l", &[Some(&[1, 2, 2]), Some(&[3]), None, Some(&[])]).into(),
            lists("m", &[Some(&[2, 3]), Some(&[3, 4]), Some(&[5]), None]).into(),
            lists("i", &[Some(&[0]), Some(&[1, 0]), Some(&[0]), Some(&[2])]).into(),
            arrays("x", &[&[1, 2], &[3, 4], &[5, 6], &[7, 8]]).into(),
            arrays("y", &[&[1, 1], &[2, 2], &[3, 3], &[0, 5]]).into(),
            Series::new("n".into(), [10_i64, 20, 30, 40]).into(),
        ],
    )
    .expect("a table")
}

type Rows = Vec<Option<Vec<Option<i64>>>>;

fn expression(id: &str, receiver: &str, arguments: &Arguments) -> Result<Expr, BuildError> {
    method(id, col(receiver), arguments)
}

fn selected(built: Expr) -> DataFrame {
    run(table().lazy().select([built.alias("out")]))
}

fn rows(built: Expr) -> Rows {
    selected(built)
        .column("out")
        .expect("a column")
        .list()
        .expect("lists")
        .amortized_iter()
        .map(|row| row.map(|row| row.as_ref().clone()))
        .map(|row| {
            row.map(|values| {
                values
                    .i64()
                    .expect("whole numbers")
                    .iter()
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

fn integer_values(values: &[i64]) -> Option<Vec<Option<i64>>> {
    Some(values.iter().copied().map(Some).collect())
}

fn other(name: &str) -> Arguments {
    Arguments::new().with("other", expression_arg(col(name)))
}

fn ask(id: &str, receiver: &str, arguments: &Arguments) -> Rows {
    rows(expression(id, receiver, arguments).expect("the call builds"))
}

fn dtype(built: Expr) -> DataType {
    let planned = schema(table().lazy().select([built.alias("out")]));
    planned.get("out").expect("one column, out").clone()
}

fn list_of_int64() -> DataType {
    DataType::List(Box::new(DataType::Int64))
}

// pl.col("l").list.set_union(pl.col("m")) gives [[1, 2, 3], [3, 4], None, None]
#[test]
fn set_union_gives_each_element_of_either_list_once() {
    assert_eq!(
        ask("Expr.list.set_union", "l", &other("m")),
        vec![
            integer_values(&[1, 2, 3]),
            integer_values(&[3, 4]),
            None,
            None
        ]
    );
}

// pl.col("l").list.set_difference(pl.col("m")) gives [[1], [], None, None]
#[test]
fn set_difference_keeps_what_only_the_first_list_holds() {
    assert_eq!(
        ask("Expr.list.set_difference", "l", &other("m")),
        vec![integer_values(&[1]), integer_values(&[]), None, None]
    );
}

// pl.col("l").list.set_intersection(pl.col("m")) gives [[2], [3], None, None]
#[test]
fn set_intersection_keeps_what_both_lists_hold() {
    assert_eq!(
        ask("Expr.list.set_intersection", "l", &other("m")),
        vec![integer_values(&[2]), integer_values(&[3]), None, None]
    );
}

// pl.col("l").list.set_symmetric_difference(pl.col("m")) gives [[1, 3], [4], None, None]
#[test]
fn set_symmetric_difference_keeps_what_only_one_list_holds() {
    assert_eq!(
        ask("Expr.list.set_symmetric_difference", "l", &other("m")),
        vec![integer_values(&[1, 3]), integer_values(&[4]), None, None]
    );
}

// pl.col("l").list.set_union(pl.col("m")) plans List(Int64)
#[test]
fn a_set_of_two_lists_is_a_list_of_the_receivers_dtype() {
    let built = expression("Expr.list.set_union", "l", &other("m")).expect("builds");
    assert_eq!(dtype(built), list_of_int64());
}

// pl.col("l").list.set_union(pl.lit([2, 9])) gives [[1, 2, 9], [3, 2, 9], None, [2, 9]]
#[test]
fn a_set_broadcasts_a_list_literal_beside_every_row() {
    let list_literal = function(
        "polars.lit",
        &Arguments::new().with(
            "value",
            many(vec![Argument::Integer(2), Argument::Integer(9)]),
        ),
    )
    .expect("a typed list builds");
    let arguments = Arguments::new().with("other", expression_arg(list_literal));
    assert_eq!(
        ask("Expr.list.set_union", "l", &arguments),
        vec![
            integer_values(&[1, 2, 9]),
            integer_values(&[3, 2, 9]),
            None,
            integer_values(&[2, 9])
        ]
    );
}

// pl.col("l").list.concat(pl.col("m")) gives [[1, 2, 2, 2, 3], [3, 3, 4], None, None]
#[test]
fn concat_joins_the_lists_of_each_row() {
    let arguments = Arguments::new().with("other", many(vec![expression_arg(col("m"))]));
    assert_eq!(
        ask("Expr.list.concat", "l", &arguments),
        vec![
            integer_values(&[1, 2, 2, 2, 3]),
            integer_values(&[3, 3, 4]),
            None,
            None
        ]
    );
}

// pl.col("l").list.concat(pl.col("n")) gives [[1, 2, 2, 10], [3, 20], None, [40]]
#[test]
fn concat_appends_a_value_to_each_list() {
    let arguments = Arguments::new().with("other", many(vec![expression_arg(col("n"))]));
    assert_eq!(
        ask("Expr.list.concat", "l", &arguments),
        vec![
            integer_values(&[1, 2, 2, 10]),
            integer_values(&[3, 20]),
            None,
            integer_values(&[40])
        ]
    );
}

// pl.col("l").list.concat([pl.col("m"), pl.col("n")]) gives
// [[1, 2, 2, 2, 3, 10], [3, 3, 4, 20], None, None]
#[test]
fn concat_joins_several_lists_in_the_order_given() {
    let arguments = Arguments::new().with(
        "other",
        many(vec![expression_arg(col("m")), expression_arg(col("n"))]),
    );
    assert_eq!(
        ask("Expr.list.concat", "l", &arguments),
        vec![
            integer_values(&[1, 2, 2, 2, 3, 10]),
            integer_values(&[3, 3, 4, 20]),
            None,
            None
        ]
    );
}

#[test]
fn concat_refuses_to_be_given_no_other_list() {
    let refused = expression("Expr.list.concat", "l", &Arguments::new());
    assert!(refused.is_err(), "{refused:?}");
}

// pl.col("m").list.gather(pl.col("i")) gives [[2], [4, 3], [5], None]
#[test]
fn gather_takes_the_indices_each_row_names() {
    let arguments = Arguments::new().with("indices", expression_arg(col("i")));
    assert_eq!(
        ask("Expr.list.gather", "m", &arguments),
        vec![
            integer_values(&[2]),
            integer_values(&[4, 3]),
            integer_values(&[5]),
            None
        ]
    );
}

// pl.col("m").list.gather(pl.lit([0])) gives [[2], [3], [5], None]
#[test]
fn gather_takes_the_same_indices_of_every_row_from_a_list_literal() {
    let list_literal = function(
        "polars.lit",
        &Arguments::new().with("value", many(vec![Argument::Integer(0)])),
    )
    .expect("a typed list builds");
    let arguments = Arguments::new().with("indices", expression_arg(list_literal));
    assert_eq!(
        ask("Expr.list.gather", "m", &arguments),
        vec![
            integer_values(&[2]),
            integer_values(&[3]),
            integer_values(&[5]),
            None
        ]
    );
}

// pl.col("l").list.gather(pl.col("i")) is refused at execution: "gather indices are out of
// bounds"
#[test]
fn gather_refuses_an_index_out_of_bounds_of_a_list_where_it_is_not_told_otherwise() {
    let arguments = Arguments::new().with("indices", expression_arg(col("i")));
    let built = expression("Expr.list.gather", "l", &arguments).expect("builds");
    crate::startup::ensure();
    let refused = table()
        .lazy()
        .select([built.alias("out")])
        .collect()
        .expect_err("the indices lie past the lists");
    assert!(refused.to_string().contains("out of bounds"), "{refused}");
}

// pl.col("l").list.gather(pl.col("i"), null_on_oob=True) gives [[1], [None, 3], None, [None]]
#[test]
fn gather_gives_a_null_for_an_index_out_of_bounds_where_it_is_told_to() {
    let arguments = Arguments::new()
        .with("indices", expression_arg(col("i")))
        .with("null_on_oob", boolean(true));
    assert_eq!(
        ask("Expr.list.gather", "l", &arguments),
        vec![
            integer_values(&[1]),
            Some(vec![None, Some(3)]),
            None,
            Some(vec![None])
        ]
    );
}

// pl.col("x").arr.dot(pl.col("y")) gives [3, 14, 33, 40] as Int64
#[test]
fn dot_multiplies_two_arrays_by_their_indices_and_sums() {
    let built = expression("Expr.arr.dot", "x", &other("y")).expect("builds");
    assert_eq!(dtype(built.clone()), DataType::Int64);
    let out = selected(built);
    let values: Vec<Option<i64>> = out
        .column("out")
        .expect("a column")
        .i64()
        .expect("whole numbers")
        .iter()
        .collect();
    assert_eq!(values, vec![Some(3), Some(14), Some(33), Some(40)]);
}

// pl.col("x").arr.dot(pl.lit([1, 10]).list.to_array(2)) gives [21, 43, 65, 87]
#[test]
fn dot_broadcasts_an_array_that_is_the_same_for_every_row() {
    let list_literal = function(
        "polars.lit",
        &Arguments::new().with(
            "value",
            many(vec![Argument::Integer(1), Argument::Integer(10)]),
        ),
    )
    .expect("a typed list builds");
    let made = method(
        "Expr.list.to_array",
        list_literal,
        &Arguments::new().with("width", Argument::Integer(2)),
    )
    .expect("an array of two");
    let arguments = Arguments::new().with("other", expression_arg(made));
    let out = selected(expression("Expr.arr.dot", "x", &arguments).expect("builds"));
    let values: Vec<Option<i64>> = out
        .column("out")
        .expect("a column")
        .i64()
        .expect("whole numbers")
        .iter()
        .collect();
    assert_eq!(values, vec![Some(21), Some(43), Some(65), Some(87)]);
}
