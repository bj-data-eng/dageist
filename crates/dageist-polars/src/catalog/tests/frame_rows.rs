//! The frame steps `remove`, `gather`, `set_sorted`, `select_seq` and `with_columns_seq`, built
//! through the catalogue. The tests of `set_sorted` hold their own tables, and the others run on a
//! table of four rows. The expected dtypes and values are what Python Polars 2.2.0 gives of the
//! same table, recorded here by hand: `LazyFrame.remove()` and its kin, each called as the test
//! says.
//!
//! | row | i    | s    | b     | u |
//! | --- | ---- | ---- | ----- | - |
//! | 0   | 1    | "a"  | true  | 1 |
//! | 1   | null | null | false | 2 |
//! | 2   | 3    | "c"  | null  | 3 |
//! | 3   | 4    | "d"  | true  | 4 |

use polars::prelude::{DataFrame, DataType, Engine, IntoLazy, LazyFrame, col, df, lit};

use crate::catalog::{Argument, Arguments};

use super::build::{
    boolean, columns, expression_arg, integers, many, no_arguments, pairs, run, schema, step,
    string,
};

fn table() -> LazyFrame {
    df!(
        "i" => [Some(1_i64), None, Some(3), Some(4)],
        "s" => [Some("a"), None, Some("c"), Some("d")],
        "b" => [Some(true), Some(false), None, Some(true)],
        "u" => [1_u8, 2, 3, 4],
    )
    .unwrap()
    .lazy()
}

fn strings(frame: &DataFrame, name: &str) -> Vec<Option<String>> {
    frame
        .column(name)
        .unwrap()
        .str()
        .unwrap()
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn booleans(frame: &DataFrame, name: &str) -> Vec<Option<bool>> {
    frame.column(name).unwrap().bool().unwrap().iter().collect()
}

fn uint8_values(frame: &DataFrame, name: &str) -> Vec<Option<u8>> {
    frame.column(name).unwrap().u8().unwrap().iter().collect()
}

fn dtypes(frame: &DataFrame) -> Vec<DataType> {
    frame
        .columns()
        .iter()
        .map(|column| column.dtype().clone())
        .collect()
}

fn names(frame: &DataFrame) -> Vec<String> {
    frame
        .columns()
        .iter()
        .map(|column| column.name().to_string())
        .collect()
}

fn own_dtypes() -> Vec<DataType> {
    vec![
        DataType::Int64,
        DataType::String,
        DataType::Boolean,
        DataType::UInt8,
    ]
}

fn stepped(id: &str, arguments: &Arguments) -> DataFrame {
    run(step(id, table(), arguments).unwrap())
}

fn integer_expression(value: i64) -> Argument {
    expression_arg(lit(value))
}

fn predicates(items: Vec<Argument>) -> Arguments {
    Arguments::new().with("predicates", many(items))
}

fn equals(constraints: Vec<(&str, Argument)>) -> Argument {
    pairs(
        constraints
            .into_iter()
            .map(|(name, value)| (columns(&[name]), value))
            .collect(),
    )
}

fn indices(indices: &[i64]) -> Argument {
    many(
        indices
            .iter()
            .map(|index| Argument::Integer(*index))
            .collect(),
    )
}

/// What `remove` gives is the table with each row of its own dtype, the ones kept.
fn kept_the_table(frame: &DataFrame) {
    assert_eq!(names(frame), ["i", "s", "b", "u"]);
    assert_eq!(dtypes(frame), own_dtypes());
}

// ---- remove ----------------------------------------------------------------

/// Python's `remove(pl.col("b"))`: the rows where the predicate is true go, and the rows where it
/// is false or null stay.
#[test]
fn remove_drops_the_rows_a_predicate_is_true_of_and_keeps_the_false_and_the_null() {
    let frame = stepped(
        "LazyFrame.remove",
        &predicates(vec![expression_arg(col("b"))]),
    );
    kept_the_table(&frame);
    assert_eq!(integers(&frame, "i"), [None, Some(3)]);
    assert_eq!(strings(&frame, "s"), [None, Some("c".into())]);
    assert_eq!(booleans(&frame, "b"), [Some(false), None]);
    assert_eq!(uint8_values(&frame, "u"), [Some(2), Some(3)]);
}

/// The reverse of `filter(pl.col("i") > 2)`, which Python keeps the rows `3` and `4` of: `remove`
/// keeps the row of the null too, which a comparison of a null gives as null.
#[test]
fn remove_is_not_the_filter_of_the_rows_left_out_where_a_predicate_is_null() {
    let given = predicates(vec![expression_arg(col("i").gt(lit(2)))]);
    let removed = stepped("LazyFrame.remove", &given);
    kept_the_table(&removed);
    assert_eq!(integers(&removed, "i"), [Some(1), None]);
    assert_eq!(uint8_values(&removed, "u"), [Some(1), Some(2)]);
    let filtered = stepped("LazyFrame.filter", &given);
    assert_eq!(integers(&filtered, "i"), [Some(3), Some(4)]);
}

/// Python's `remove(pl.col("b"), pl.col("i") > 1)`: the predicates are combined with and, so only
/// the row both are true of goes, and a row of a null stays.
#[test]
fn several_predicates_remove_the_rows_all_of_them_are_true_of() {
    let given = predicates(vec![
        expression_arg(col("b")),
        expression_arg(col("i").gt(lit(1))),
    ]);
    let frame = stepped("LazyFrame.remove", &given);
    kept_the_table(&frame);
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3)]);
    assert_eq!(uint8_values(&frame, "u"), [Some(1), Some(2), Some(3)]);
}

/// Python's `remove(i=1)`: a constraint removes the rows its column equals the value of, and a row
/// of a null stays. `remove(i=1, s="a")` removes the rows both hold of, and
/// `remove(pl.col("i") > 3, s="a")` the rows the predicate and the constraint hold of, of which
/// there are none.
#[test]
fn a_constraint_removes_the_rows_its_column_equals_and_all_of_them_together() {
    let one = Arguments::new().with("constraints", equals(vec![("i", integer_expression(1))]));
    let frame = stepped("LazyFrame.remove", &one);
    kept_the_table(&frame);
    assert_eq!(integers(&frame, "i"), [None, Some(3), Some(4)]);
    assert_eq!(uint8_values(&frame, "u"), [Some(2), Some(3), Some(4)]);

    let both = Arguments::new().with(
        "constraints",
        equals(vec![
            ("i", integer_expression(1)),
            ("s", expression_arg(lit("a"))),
        ]),
    );
    let frame = stepped("LazyFrame.remove", &both);
    assert_eq!(integers(&frame, "i"), [None, Some(3), Some(4)]);

    let apart = predicates(vec![expression_arg(col("i").gt(lit(3)))])
        .with("constraints", equals(vec![("s", expression_arg(lit("a")))]));
    let frame = stepped("LazyFrame.remove", &apart);
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3), Some(4)]);
}

/// Python's `remove()`: given no predicate to remove by it removes every row, and keeps the
/// columns and their dtypes.
#[test]
fn a_remove_of_no_predicate_and_no_constraint_removes_every_row() {
    let frame = stepped("LazyFrame.remove", &no_arguments());
    kept_the_table(&frame);
    assert_eq!(frame.height(), 0);
}

/// Python's `remove(pl.col("b"), pl.col("b").not_())`: no row is true of both, so none goes.
#[test]
fn a_remove_of_predicates_no_row_is_true_of_together_removes_none() {
    let given = predicates(vec![
        expression_arg(col("b")),
        expression_arg(col("b").not()),
    ]);
    let frame = stepped("LazyFrame.remove", &given);
    kept_the_table(&frame);
    assert_eq!(frame.height(), 4);
}

/// Polars' `remove` is the filter turned over, so it takes a predicate that is no Boolean: the rows
/// `u` is above two of go.
#[test]
fn a_remove_takes_a_comparison_of_a_numeric_column_as_a_predicate() {
    let given = predicates(vec![expression_arg(col("u").gt(lit(2)))]);
    let frame = stepped("LazyFrame.remove", &given);
    kept_the_table(&frame);
    assert_eq!(integers(&frame, "i"), [Some(1), None]);
}

// ---- gather ----------------------------------------------------------------

/// Python's `gather([0, 2])`: the rows at the indices, in the order given, each column keeping its
/// dtype.
#[test]
fn gather_takes_the_rows_at_the_indices_of_a_list_in_its_order() {
    let frame = stepped(
        "LazyFrame.gather",
        &Arguments::new().with("indices", indices(&[0, 2])),
    );
    assert_eq!(dtypes(&frame), own_dtypes());
    assert_eq!(integers(&frame, "i"), [Some(1), Some(3)]);
    assert_eq!(strings(&frame, "s"), [Some("a".into()), Some("c".into())]);
    assert_eq!(booleans(&frame, "b"), [Some(true), None]);
    assert_eq!(uint8_values(&frame, "u"), [Some(1), Some(3)]);

    // `gather([3, 0, 0])`: an index may come twice, and the order is the list's.
    let frame = stepped(
        "LazyFrame.gather",
        &Arguments::new().with("indices", indices(&[3, 0, 0])),
    );
    assert_eq!(integers(&frame, "i"), [Some(4), Some(1), Some(1)]);
    assert_eq!(uint8_values(&frame, "u"), [Some(4), Some(1), Some(1)]);
}

/// Python's `gather([-1])` and `gather([-4])`: a negative index counts from the last row.
#[test]
fn gather_counts_a_negative_index_from_the_last_row() {
    let last = stepped(
        "LazyFrame.gather",
        &Arguments::new().with("indices", indices(&[-1])),
    );
    assert_eq!(integers(&last, "i"), [Some(4)]);
    let first = stepped(
        "LazyFrame.gather",
        &Arguments::new().with("indices", indices(&[-4])),
    );
    assert_eq!(integers(&first, "i"), [Some(1)]);
}

/// Python's `gather([])`: no index gives no row, and the table's columns and dtypes stay.
#[test]
fn gather_of_no_index_gives_no_row_and_the_columns() {
    let frame = stepped(
        "LazyFrame.gather",
        &Arguments::new().with("indices", indices(&[])),
    );
    assert_eq!(names(&frame), ["i", "s", "b", "u"]);
    assert_eq!(dtypes(&frame), own_dtypes());
    assert_eq!(frame.height(), 0);
}

/// Python's `gather([1, 7], null_on_oob=True)`: an index out of bounds gives a row of nulls, where
/// without the option it is an error, `gather indices are out of bounds`. A negative index before
/// the first row, `-9`, is out of bounds too.
#[test]
fn gather_gives_a_row_of_nulls_for_an_index_out_of_bounds_only_where_asked() {
    let asked = Arguments::new()
        .with("indices", indices(&[1, 7]))
        .with("null_on_oob", boolean(true));
    let frame = stepped("LazyFrame.gather", &asked);
    assert_eq!(dtypes(&frame), own_dtypes());
    assert_eq!(integers(&frame, "i"), [None, None]);
    assert_eq!(strings(&frame, "s"), [None, None]);
    assert_eq!(booleans(&frame, "b"), [Some(false), None]);
    assert_eq!(uint8_values(&frame, "u"), [Some(2), None]);

    let past = Arguments::new()
        .with("indices", indices(&[-9, 1]))
        .with("null_on_oob", boolean(true));
    let frame = stepped("LazyFrame.gather", &past);
    assert_eq!(booleans(&frame, "b"), [None, Some(false)]);
    assert_eq!(uint8_values(&frame, "u"), [None, Some(2)]);

    for refused in [
        Arguments::new().with("indices", indices(&[1, 7])),
        Arguments::new()
            .with("indices", indices(&[1, 7]))
            .with("null_on_oob", boolean(false)),
        Arguments::new().with("indices", indices(&[-5])),
    ] {
        let error = step("LazyFrame.gather", table(), &refused)
            .unwrap()
            .collect()
            .expect_err("an index past the rows");
        assert!(
            error
                .to_string()
                .contains("gather indices are out of bounds"),
            "{error}"
        );
    }
}

/// Python's `gather(pl.col("u") - 1)`, `gather(2)` and `gather(pl.lit(2))`: an expression is
/// selected from the table, and its values are the indices, whatever integer dtype it has: the
/// `UInt8` column less one is `[0, 1, 2, 3]`, every row; an integer is the row at it.
#[test]
fn gather_takes_the_indices_an_expression_gives_of_any_integer_dtype() {
    let by_column = Arguments::new().with("indices", expression_arg(col("u") - lit(1_u8)));
    let frame = stepped("LazyFrame.gather", &by_column);
    assert_eq!(dtypes(&frame), own_dtypes());
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3), Some(4)]);

    let by_integer = Arguments::new().with("indices", integer_expression(2));
    let frame = stepped("LazyFrame.gather", &by_integer);
    assert_eq!(integers(&frame, "i"), [Some(3)]);
    assert_eq!(booleans(&frame, "b"), [None]);

    // `-1 * u`, as `Int64` indices: `[-1, -2, -3, -4]`, the rows from the last.
    let negative = Arguments::new().with(
        "indices",
        expression_arg(col("u").cast(DataType::Int64) * lit(-1_i64)),
    );
    let frame = stepped("LazyFrame.gather", &negative);
    assert_eq!(integers(&frame, "i"), [Some(4), Some(3), None, Some(1)]);
    assert_eq!(
        strings(&frame, "s"),
        [Some("d".into()), Some("c".into()), None, Some("a".into())]
    );
}

/// Python's `gather(pl.col("i") - 1)`, where `i - 1` is `[0, null, 2, 3]`: a null index gives a row
/// of nulls, whether or not `null_on_oob` is asked.
#[test]
fn gather_gives_a_row_of_nulls_for_a_null_index() {
    let by_column = Arguments::new().with("indices", expression_arg(col("i") - lit(1)));
    let frame = stepped("LazyFrame.gather", &by_column);
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3), Some(4)]);
    assert_eq!(booleans(&frame, "b"), [Some(true), None, None, Some(true)]);
    assert_eq!(uint8_values(&frame, "u"), [Some(1), None, Some(3), Some(4)]);
}

/// Indices given as a list are 64-bit integers, and a list that holds anything else is no list of
/// indices.
#[test]
fn gather_refuses_a_list_that_holds_a_value_that_is_no_integer() {
    let given = Arguments::new().with("indices", many(vec![string("a")]));
    assert!(step("LazyFrame.gather", table(), &given).is_err());
}

// ---- select_seq and with_columns_seq --------------------------------------

/// Python's `select_seq(pl.col("i"), x=pl.col("s"))`: the columns named, in order, with the dtypes
/// `select` gives them.
#[test]
fn select_seq_gives_the_columns_it_is_asked_for_in_order() {
    let given = Arguments::new()
        .with("exprs", many(vec![expression_arg(col("i"))]))
        .with(
            "named_exprs",
            pairs(vec![(columns(&["x"]), expression_arg(col("s")))]),
        );
    let frame = stepped("LazyFrame.select_seq", &given);
    assert_eq!(names(&frame), ["i", "x"]);
    assert_eq!(dtypes(&frame), [DataType::Int64, DataType::String]);
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3), Some(4)]);
    assert_eq!(
        strings(&frame, "x"),
        [Some("a".into()), None, Some("c".into()), Some("d".into())]
    );
}

/// Python's `select_seq(pl.col("u") + 1, y=pl.col("i").sum())`: a value of one row beside a column
/// is repeated to its rows, as `select` does.
#[test]
fn select_seq_repeats_the_scalar_beside_a_column() {
    let given = Arguments::new()
        .with("exprs", many(vec![expression_arg(col("u") + lit(1_u8))]))
        .with(
            "named_exprs",
            pairs(vec![(columns(&["y"]), expression_arg(col("i").sum()))]),
        );
    let frame = stepped("LazyFrame.select_seq", &given);
    assert_eq!(names(&frame), ["u", "y"]);
    assert_eq!(dtypes(&frame), [DataType::UInt8, DataType::Int64]);
    assert_eq!(
        uint8_values(&frame, "u"),
        [Some(2), Some(3), Some(4), Some(5)]
    );
    assert_eq!(integers(&frame, "y"), [Some(8); 4]);
}

/// Python's `select_seq()`: no expression gives a table of no columns.
#[test]
fn select_seq_of_no_expressions_is_a_table_of_no_columns() {
    let frame = stepped("LazyFrame.select_seq", &no_arguments());
    assert_eq!(frame.width(), 0);
}

/// Python's `with_columns_seq(pl.col("i") + 1, x=pl.col("s"))`: a column of an expression that is
/// named as one of the table's is replaced in its place, and a new name is added after the table's.
#[test]
fn with_columns_seq_replaces_a_column_of_the_same_name_and_adds_the_others_after() {
    let given = Arguments::new()
        .with("exprs", many(vec![expression_arg(col("i") + lit(1))]))
        .with(
            "named_exprs",
            pairs(vec![(columns(&["x"]), expression_arg(col("s")))]),
        );
    let frame = stepped("LazyFrame.with_columns_seq", &given);
    assert_eq!(names(&frame), ["i", "s", "b", "u", "x"]);
    assert_eq!(
        dtypes(&frame),
        [
            DataType::Int64,
            DataType::String,
            DataType::Boolean,
            DataType::UInt8,
            DataType::String
        ]
    );
    assert_eq!(integers(&frame, "i"), [Some(2), None, Some(4), Some(5)]);
    assert_eq!(
        strings(&frame, "x"),
        [Some("a".into()), None, Some("c".into()), Some("d".into())]
    );
}

/// Python's `with_columns_seq(t=pl.col("i").sum())`: the scalar fills the rows of the new
/// column; and `with_columns_seq()` keeps the table as it is.
#[test]
fn with_columns_seq_repeats_the_scalar_and_of_no_expressions_keeps_the_table() {
    let given = Arguments::new().with(
        "named_exprs",
        pairs(vec![(columns(&["t"]), expression_arg(col("i").sum()))]),
    );
    let frame = stepped("LazyFrame.with_columns_seq", &given);
    assert_eq!(names(&frame), ["i", "s", "b", "u", "t"]);
    assert_eq!(integers(&frame, "t"), [Some(8); 4]);
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3), Some(4)]);

    let frame = stepped("LazyFrame.with_columns_seq", &no_arguments());
    assert_eq!(names(&frame), ["i", "s", "b", "u"]);
    assert_eq!(dtypes(&frame), own_dtypes());
}

/// What the steps give is what the engine plans: the schema of each of them without running it.
#[test]
fn the_schemas_the_steps_resolve_are_the_dtypes_they_run_to() {
    for (id, arguments) in [
        (
            "LazyFrame.remove",
            predicates(vec![expression_arg(col("b"))]),
        ),
        ("LazyFrame.remove", no_arguments()),
        (
            "LazyFrame.gather",
            Arguments::new().with("indices", indices(&[0, 2])),
        ),
        (
            "LazyFrame.gather",
            Arguments::new().with("indices", expression_arg(col("u") - lit(1_u8))),
        ),
    ] {
        let planned = schema(step(id, table(), &arguments).unwrap());
        let dtypes: Vec<DataType> = planned.iter_values().cloned().collect();
        assert_eq!(dtypes, own_dtypes(), "{id}");
    }
}

// `set_sorted` changes no value, and Polars does not check its claim, so these tests claim an order
// that is false of the rows and then sort by the claimed columns. The streaming engine leaves a
// `sort` out where the claim of the plan names the same columns with the same `descending` and
// `nulls_last`, so the rows stay as they are there, and sorts them elsewhere. Each expected list is
// what Python Polars 2.2.0 gives of the same table and calls, with `engine="streaming"`.

/// The rows of `frame` as the streaming engine sorts them by `by`, each key with its `descending`
/// and `nulls_last`.
fn sorted_after(
    frame: LazyFrame,
    by: &[&str],
    descending: &[bool],
    nulls_last: &[bool],
) -> DataFrame {
    let keys = Arguments::new()
        .with(
            "by",
            many(by.iter().map(|name| expression_arg(col(*name))).collect()),
        )
        .with(
            "descending",
            many(descending.iter().copied().map(boolean).collect()),
        )
        .with(
            "nulls_last",
            many(nulls_last.iter().copied().map(boolean).collect()),
        );
    let sorted = step("LazyFrame.sort", frame, &keys).unwrap();
    crate::startup::ensure();
    sorted
        .collect_with_engine(Engine::Streaming)
        .expect("rows")
        .unwrap_single()
}

fn claimed(frame: LazyFrame, arguments: Arguments) -> LazyFrame {
    step("LazyFrame.set_sorted", frame, &arguments).unwrap()
}

#[test]
fn set_sorted_claims_the_order_that_descending_and_nulls_last_say() {
    // `a` is 2, null, 1, which no order is true of.
    let table = || df!("a" => [Some(2_i64), None, Some(1)]).unwrap().lazy();
    let settings = [(false, false), (false, true), (true, false), (true, true)];
    let sorted_rows = |(descending, nulls_last): (bool, bool)| match (descending, nulls_last) {
        (false, false) => vec![None, Some(1), Some(2)],
        (false, true) => vec![Some(1), Some(2), None],
        (true, false) => vec![None, Some(2), Some(1)],
        (true, true) => vec![Some(2), Some(1), None],
    };
    for claim in settings {
        for sort in settings {
            let arguments = Arguments::new()
                .with("column", columns(&["a"]))
                .with("descending", boolean(claim.0))
                .with("nulls_last", boolean(claim.1));
            let out = sorted_after(claimed(table(), arguments), &["a"], &[sort.0], &[sort.1]);
            let expected = if claim == sort {
                vec![Some(2), None, Some(1)]
            } else {
                sorted_rows(sort)
            };
            assert_eq!(
                integers(&out, "a"),
                expected,
                "claim {claim:?}, sort {sort:?}"
            );
        }
    }
    // Neither parameter given is `False` for both.
    let left_out = Arguments::new().with("column", columns(&["a"]));
    let out = sorted_after(claimed(table(), left_out), &["a"], &[false], &[false]);
    assert_eq!(integers(&out, "a"), [Some(2), None, Some(1)]);
}

#[test]
fn set_sorted_claims_every_column_it_names_each_with_its_own_booleans() {
    // `a` holds one value and `b` 2, 3, 1, so that a sort by `a` and `b` moves the rows only where
    // the claim does not reach `b`, or claims it in another order.
    let table = || {
        df!("a" => [1_i64, 1, 1], "b" => [2_i64, 3, 1])
            .unwrap()
            .lazy()
    };
    let kept = vec![Some(2), Some(3), Some(1)];
    let sorted = vec![Some(1), Some(2), Some(3)];
    let b = |arguments: Arguments, descending: [bool; 2], nulls_last: [bool; 2]| {
        integers(
            &sorted_after(
                claimed(table(), arguments),
                &["a", "b"],
                &descending,
                &nulls_last,
            ),
            "b",
        )
    };
    let neither = [false, false];
    let first = || Arguments::new().with("column", columns(&["a"]));
    let both = || first().with("more_columns", many(vec![columns(&["b"])]));
    assert_eq!(b(first(), neither, neither), sorted);
    assert_eq!(b(both(), neither, neither), kept);
    // A list of names in `column` is those columns.
    let listed = Arguments::new().with("column", columns(&["a", "b"]));
    assert_eq!(b(listed, neither, neither), kept);

    let each = |parameter: &'static str, booleans: &[bool]| {
        both().with(
            parameter,
            many(booleans.iter().copied().map(boolean).collect()),
        )
    };
    // One Boolean for each column, in the order of the columns.
    let second = [false, true];
    assert_eq!(b(each("descending", &second), second, neither), kept);
    assert_eq!(
        b(each("descending", &second), neither, neither),
        vec![Some(1), Some(2), Some(3)]
    );
    assert_eq!(b(each("nulls_last", &second), neither, second), kept);
    assert_eq!(b(each("nulls_last", &second), neither, neither), sorted);
    // A list of one Boolean applies to every column.
    let all = [true, true];
    assert_eq!(
        b(each("descending", &[true]), all, neither),
        vec![Some(2), Some(3), Some(1)]
    );
    assert_eq!(b(each("nulls_last", &[true]), neither, all), kept);
    assert_eq!(b(each("nulls_last", &[true]), neither, second), sorted);
}

#[test]
fn set_sorted_refuses_the_booleans_that_python_refuses_in_its_words() {
    let table = || df!("a" => [1_i64], "b" => [2_i64]).unwrap().lazy();
    let refused = |arguments: Arguments| match step("LazyFrame.set_sorted", table(), &arguments) {
        Ok(_) => panic!("accepted"),
        Err(error) => error.to_string(),
    };
    let two = || {
        Arguments::new()
            .with("column", columns(&["a"]))
            .with("more_columns", many(vec![columns(&["b"])]))
    };
    let booleans = |count: usize| many(vec![boolean(true); count]);
    // Python words the length of either list, `descending` first, and a `None` in either list
    // before both lengths.
    let said = refused(
        two()
            .with("descending", booleans(3))
            .with("nulls_last", booleans(0)),
    );
    assert!(
        said.contains("`set_sorted` expects the same amount of `columns` as `descending` values."),
        "{said}"
    );
    let said = refused(two().with("nulls_last", booleans(0)));
    assert!(
        said.contains("`set_sorted` expects the same amount of `columns` as `nulls_last` values."),
        "{said}"
    );
    let said = refused(
        two()
            .with("descending", booleans(3))
            .with("nulls_last", many(vec![Argument::Boolean(None)])),
    );
    assert!(
        said.contains("'None' is not an instance of 'bool'"),
        "{said}"
    );
    // An empty list of columns takes an empty list of Booleans, or one.
    let none = || Arguments::new().with("column", columns(&[]));
    for count in [0, 1] {
        assert!(
            step(
                "LazyFrame.set_sorted",
                table(),
                &none().with("descending", booleans(count))
            )
            .is_ok()
        );
    }
    let said = refused(none().with("descending", booleans(2)));
    assert!(said.contains("as `descending` values."), "{said}");
}
