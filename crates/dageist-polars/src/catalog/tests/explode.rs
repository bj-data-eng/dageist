//! `Expr.explode`, `Expr.list.explode` and `Expr.arr.explode`, built through the catalogue and run on
//! small tables. The expected values are written here by hand, each as Python Polars 2.2.0 gives it
//! of `pl.col("a").explode(...)`, `pl.col("a").list.explode(...)` and
//! `pl.col("a").arr.explode(...)`, the first two of which are one native call.

use polars::prelude::{
    DataFrame, DataType, Expr, IntoLazy, IntoSeries, ListChunked, NamedFrom, Series, TimeUnit,
    TimeZone, col,
};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, method, no_arguments, run};

/// The two methods that are the native explode of the expression, which Polars reads of a list, of
/// an array and of a column that is neither alike.
const COLUMN_EXPLODES: [&str; 2] = ["Expr.explode", "Expr.list.explode"];

/// The frame `frame` selected through `expression`, as the column `out`.
fn selected(frame: &DataFrame, expression: Expr) -> Series {
    run(frame.clone().lazy().select([expression.alias("out")]))
        .column("out")
        .expect("a column")
        .as_materialized_series()
        .clone()
}

/// The Booleans of the two methods, each given as a document gives it.
fn booleans(empty_as_null: Option<bool>, keep_nulls: Option<bool>) -> Arguments {
    let mut arguments = Arguments::new();
    if let Some(set) = empty_as_null {
        arguments = arguments.with("empty_as_null", boolean(set));
    }
    if let Some(set) = keep_nulls {
        arguments = arguments.with("keep_nulls", boolean(set));
    }
    arguments
}

/// The four settings of the Booleans that differ, as `(empty_as_null, keep_nulls)`: the defaults,
/// an empty list given a null, a null list given no value, and both.
const SETTINGS: [(Option<bool>, Option<bool>); 4] = [
    (None, None),
    (Some(true), None),
    (None, Some(false)),
    (Some(true), Some(false)),
];

/// A column `a` of lists of integers: each row is its elements, or a null list.
fn lists(rows: &[Option<&[i64]>]) -> DataFrame {
    let lists = ListChunked::from_iter(
        rows.iter()
            .map(|row| row.map(|elements| Series::new("".into(), elements))),
    )
    .into_series()
    .with_name("a".into());
    DataFrame::new(rows.len(), vec![lists.into()]).unwrap()
}

fn integers(series: &Series) -> Vec<Option<i64>> {
    series.i64().expect("integers").iter().collect()
}

/// The rows of lists whose four settings give four different numbers of values, so that a builder
/// that reads a Boolean as the other, or not at all, gives another column: `[1, 2]`, two empty
/// lists, a null list and `[3]`.
fn lists_of_each_kind() -> DataFrame {
    lists(&[Some(&[1, 2]), Some(&[]), Some(&[]), None, Some(&[3])])
}

/// Each list gives its elements in the order the rows hold them; an empty list gives no value,
/// unless `empty_as_null` is told to give a null for it; a null list gives one null, unless
/// `keep_nulls` is told not to. Python Polars 2.2.0 gives, of `[[1, 2], [], [], None, [3]]`:
///
/// | `empty_as_null` | `keep_nulls` | values |
/// | --- | --- | --- |
/// | absent | absent | `1, 2, null, 3` |
/// | true | absent | `1, 2, null, null, null, 3` |
/// | absent | false | `1, 2, 3` |
/// | true | false | `1, 2, null, null, 3` |
fn list_explode_gives_each_element_and_reads_each_boolean(id: &str) {
    let frame = lists_of_each_kind();
    let expected: [Vec<Option<i64>>; 4] = [
        vec![Some(1), Some(2), None, Some(3)],
        vec![Some(1), Some(2), None, None, None, Some(3)],
        vec![Some(1), Some(2), Some(3)],
        vec![Some(1), Some(2), None, None, Some(3)],
    ];
    for ((empty_as_null, keep_nulls), expected) in SETTINGS.into_iter().zip(expected) {
        let exploded = selected(
            &frame,
            method(id, col("a"), &booleans(empty_as_null, keep_nulls)).expect("the method builds"),
        );
        assert_eq!(
            integers(&exploded),
            expected,
            "{id}: empty_as_null {empty_as_null:?}, keep_nulls {keep_nulls:?}"
        );
        assert_eq!(exploded.dtype(), &DataType::Int64);
    }
}

/// The two Booleans written as their defaults, `empty_as_null` false and `keep_nulls` true, are
/// the defaults, and the one written as the other is not.
fn a_boolean_written_as_its_default_is_the_default(id: &str) {
    let frame = lists_of_each_kind();
    let by_default = selected(
        &frame,
        method(id, col("a"), &no_arguments()).expect("the method builds"),
    );
    let written = selected(
        &frame,
        method(id, col("a"), &booleans(Some(false), Some(true))).expect("the method builds"),
    );
    assert_eq!(integers(&written), integers(&by_default));
    let swapped = selected(
        &frame,
        method(id, col("a"), &booleans(Some(true), Some(false))).expect("the method builds"),
    );
    assert_ne!(integers(&swapped), integers(&by_default));
}

#[test]
fn explode_and_list_explode_give_each_element_and_read_each_boolean() {
    for id in COLUMN_EXPLODES {
        list_explode_gives_each_element_and_reads_each_boolean(id);
    }
}

#[test]
fn explode_and_list_explode_read_a_boolean_written_as_its_default_as_the_default() {
    for id in COLUMN_EXPLODES {
        a_boolean_written_as_its_default_is_the_default(id);
    }
}

#[test]
fn explode_and_list_explode_give_the_dtype_of_the_elements_one_level_down() {
    for id in COLUMN_EXPLODES {
        list_explode_gives_the_dtype_of_the_elements_one_level_down(id);
    }
}

#[test]
fn explode_and_list_explode_keep_the_unit_and_the_zone_of_the_elements() {
    for id in COLUMN_EXPLODES {
        list_explode_keeps_the_unit_and_the_zone_of_the_elements(id);
    }
}

#[test]
fn explode_and_list_explode_give_a_flat_column_as_it_is_and_an_array_as_its_elements() {
    for id in COLUMN_EXPLODES {
        list_explode_gives_a_flat_column_as_it_is_and_an_array_as_its_elements(id);
    }
}

/// The defaults the catalogue declares for the two Booleans are Python's, `False` and `True`, and
/// the builders read them as the catalogue declares them: the Booleans written as the entry
/// declares them give what leaving them out gives, of each method, on rows whose four settings
/// give four numbers of values.
#[test]
fn the_defaults_the_catalogue_declares_are_the_defaults_the_builders_read() {
    let lists = lists_of_each_kind();
    let arrays = arrays_of_width(0, &[Some(&[]), None, Some(&[]), Some(&[]), None]);
    for (id, frame) in [
        ("Expr.explode", &lists),
        ("Expr.list.explode", &lists),
        ("Expr.arr.explode", &arrays),
    ] {
        let entry = dageist_catalog::entry(id).expect("an entry of the catalogue");
        let declared: Vec<(&str, dageist_catalog::ParameterDefault)> = entry
            .parameters()
            .iter()
            .map(|parameter| (parameter.name(), parameter.default()))
            .collect();
        assert_eq!(
            declared,
            [
                (
                    "empty_as_null",
                    dageist_catalog::ParameterDefault::Python("False")
                ),
                (
                    "keep_nulls",
                    dageist_catalog::ParameterDefault::Python("True")
                ),
            ],
            "{id}"
        );
        let as_declared = booleans(Some(false), Some(true));
        let left_out = selected(
            frame,
            method(id, col("a"), &no_arguments()).expect("the method builds"),
        );
        let written = selected(
            frame,
            method(id, col("a"), &as_declared).expect("the method builds"),
        );
        assert_eq!(integers(&written), integers(&left_out), "{id}");
        // The settings give different numbers of values, so a default read as the other is seen.
        let other = selected(
            frame,
            method(id, col("a"), &booleans(Some(true), Some(false))).expect("the method builds"),
        );
        assert_ne!(integers(&other), integers(&left_out), "{id}");
    }
}

/// A list of lists gives its lists, one level and no more, and a list of strings gives strings:
/// Python Polars 2.2.0 gives `List(Int64)` of `[[[1], [2, 3]], [], null]`, as `[1]`, `[2, 3]` and
/// a null, and `String` of `[["x", "y"], null, ["z"]]`, as `x`, `y`, a null and `z`.
fn list_explode_gives_the_dtype_of_the_elements_one_level_down(id: &str) {
    let inner = |values: &[i64]| Series::new("".into(), values);
    let lists_of_lists = ListChunked::from_iter([
        Some(ListChunked::from_iter([Some(inner(&[1])), Some(inner(&[2, 3]))]).into_series()),
        Some(Series::new_empty(
            "".into(),
            &DataType::List(Box::new(DataType::Int64)),
        )),
        None,
    ])
    .into_series()
    .with_name("a".into())
    .cast(&DataType::List(Box::new(DataType::List(Box::new(
        DataType::Int64,
    )))))
    .unwrap();
    let frame = DataFrame::new(3, vec![lists_of_lists.into()]).unwrap();
    let exploded = selected(
        &frame,
        method(id, col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(exploded.dtype(), &DataType::List(Box::new(DataType::Int64)));
    let rows = exploded.list().unwrap();
    let read: Vec<Option<Vec<Option<i64>>>> = (0..rows.len())
        .map(|at| {
            rows.get_as_series(at)
                .map(|row| row.i64().unwrap().iter().collect())
        })
        .collect();
    assert_eq!(
        read,
        [Some(vec![Some(1)]), Some(vec![Some(2), Some(3)]), None]
    );

    let words = ListChunked::from_iter([
        Some(Series::new("".into(), ["x", "y"])),
        None,
        Some(Series::new("".into(), ["z"])),
    ])
    .into_series()
    .with_name("a".into());
    let frame = DataFrame::new(3, vec![words.into()]).unwrap();
    let exploded = selected(
        &frame,
        method(id, col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(exploded.dtype(), &DataType::String);
    assert_eq!(
        exploded.str().unwrap().iter().collect::<Vec<_>>(),
        [Some("x"), Some("y"), None, Some("z")]
    );
}

/// The unit and the zone of the elements are kept: Python Polars 2.2.0 plans
/// `Datetime(time_unit='ms', time_zone='UTC')` of a list of them.
fn list_explode_keeps_the_unit_and_the_zone_of_the_elements(id: &str) {
    let datetimes = DataType::Datetime(TimeUnit::Milliseconds, Some(TimeZone::UTC));
    let lists = ListChunked::from_iter([Some(Series::new("".into(), [1_i64, 2])), None])
        .into_series()
        .with_name("a".into())
        .cast(&DataType::List(Box::new(datetimes.clone())))
        .unwrap();
    let frame = DataFrame::new(2, vec![lists.into()]).unwrap();
    let exploded = selected(
        &frame,
        method(id, col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(exploded.dtype(), &datetimes);
    assert_eq!(exploded.len(), 3);
}

/// `list.explode` is the native explode of the expression: a column that is no list is given as
/// it is, and an array gives its elements as `arr.explode` does. Python Polars 2.2.0 gives
/// `[1, null, 3]` of that column, and `[1, 2, null, 3, 4]` of `[[1, 2], null, [3, 4]]`.
fn list_explode_gives_a_flat_column_as_it_is_and_an_array_as_its_elements(id: &str) {
    let flat = DataFrame::new(
        3,
        vec![Series::new("a".into(), [Some(1_i64), None, Some(3)]).into()],
    )
    .unwrap();
    let exploded = selected(
        &flat,
        method(id, col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(integers(&exploded), [Some(1), None, Some(3)]);

    let arrays = arrays_of_width(2, &[Some(&[1, 2]), None, Some(&[3, 4])]);
    let exploded = selected(
        &arrays,
        method(id, col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(exploded.dtype(), &DataType::Int64);
    assert_eq!(
        integers(&exploded),
        [Some(1), Some(2), None, Some(3), Some(4)]
    );
}

/// A column `a` of arrays of integers of `width`.
fn arrays_of_width(width: usize, rows: &[Option<&[i64]>]) -> DataFrame {
    let arrays = ListChunked::from_iter(
        rows.iter()
            .map(|row| row.map(|elements| Series::new("".into(), elements))),
    )
    .into_series()
    .with_name("a".into())
    .cast(&DataType::Array(Box::new(DataType::Int64), width))
    .unwrap();
    DataFrame::new(rows.len(), vec![arrays.into()]).unwrap()
}

/// An array of width two gives its two elements, a null array one null or, told not to keep it,
/// none, and an array of width 0, which holds no element, gives none, or one null where
/// `empty_as_null` is told to give it. Python Polars 2.2.0 gives, of `[[1, 2], null, [3, 4]]`:
///
/// | `empty_as_null` | `keep_nulls` | values |
/// | --- | --- | --- |
/// | absent | absent | `1, 2, null, 3, 4` |
/// | true | absent | `1, 2, null, 3, 4` |
/// | absent | false | `1, 2, 3, 4` |
/// | true | false | `1, 2, 3, 4` |
///
/// and of `[[], null, []]`, whose four settings give four different numbers of values:
///
/// | `empty_as_null` | `keep_nulls` | values |
/// | --- | --- | --- |
/// | absent | absent | `null` |
/// | true | absent | `null, null, null` |
/// | absent | false | none |
/// | true | false | `null, null` |
#[test]
fn arr_explode_gives_each_element_and_reads_each_boolean() {
    let wide = arrays_of_width(2, &[Some(&[1, 2]), None, Some(&[3, 4])]);
    let wide_expected: [Vec<Option<i64>>; 4] = [
        vec![Some(1), Some(2), None, Some(3), Some(4)],
        vec![Some(1), Some(2), None, Some(3), Some(4)],
        vec![Some(1), Some(2), Some(3), Some(4)],
        vec![Some(1), Some(2), Some(3), Some(4)],
    ];
    let empty = arrays_of_width(0, &[Some(&[]), None, Some(&[])]);
    let empty_expected: [Vec<Option<i64>>; 4] =
        [vec![None], vec![None, None, None], vec![], vec![None, None]];
    for (((empty_as_null, keep_nulls), wide_expected), empty_expected) in
        SETTINGS.into_iter().zip(wide_expected).zip(empty_expected)
    {
        for (frame, expected) in [(&wide, wide_expected), (&empty, empty_expected)] {
            let exploded = selected(
                frame,
                method(
                    "Expr.arr.explode",
                    col("a"),
                    &booleans(empty_as_null, keep_nulls),
                )
                .expect("the method builds"),
            );
            assert_eq!(
                integers(&exploded),
                expected,
                "empty_as_null {empty_as_null:?}, keep_nulls {keep_nulls:?}"
            );
            assert_eq!(exploded.dtype(), &DataType::Int64);
        }
    }
}

/// An array of arrays gives its arrays, one level, as Python Polars 2.2.0 plans `Array(Int64, 2)`
/// of an array of arrays of width one.
#[test]
fn arr_explode_gives_the_arrays_an_array_holds_and_no_more() {
    let pairs = ListChunked::from_iter([
        Some(ListChunked::from_iter([Some(Series::new("".into(), [1_i64, 2]))]).into_series()),
        None,
    ])
    .into_series()
    .with_name("a".into())
    .cast(&DataType::Array(
        Box::new(DataType::Array(Box::new(DataType::Int64), 2)),
        1,
    ))
    .unwrap();
    let frame = DataFrame::new(2, vec![pairs.into()]).unwrap();
    let exploded = selected(
        &frame,
        method("Expr.arr.explode", col("a"), &no_arguments()).expect("the method builds"),
    );
    assert_eq!(
        exploded.dtype(),
        &DataType::Array(Box::new(DataType::Int64), 2)
    );
    assert_eq!(exploded.len(), 2);
}

/// Python's `arr.explode` is a function of the array namespace, which Polars refuses of a list and
/// of a column that is neither at schema resolution: "expected Array datatype for array
/// operation", where `list.explode`, the native explode of the expression, takes both.
#[test]
fn arr_explode_is_refused_of_a_list_and_of_a_flat_column_where_list_explode_takes_them() {
    let lists = lists(&[Some(&[1, 2]), None]);
    let flat =
        DataFrame::new(2, vec![Series::new("a".into(), [Some(1_i64), None]).into()]).unwrap();
    for frame in [&lists, &flat] {
        let planned = |id: &str| {
            frame
                .clone()
                .lazy()
                .select([method(id, col("a"), &no_arguments()).expect("the method builds")])
                .collect_schema()
        };
        let refused = planned("Expr.arr.explode").expect_err("Polars refuses an array explode");
        assert!(
            refused
                .to_string()
                .contains("expected Array datatype for array operation"),
            "{refused}"
        );
        for id in COLUMN_EXPLODES {
            planned(id).expect("Polars takes the native explode");
        }
    }
}

/// An argument that is not a Boolean is refused by the builder, as for every Boolean.
#[test]
fn an_argument_that_is_no_boolean_is_refused() {
    for id in ["Expr.explode", "Expr.list.explode", "Expr.arr.explode"] {
        let refused = method(
            id,
            col("a"),
            &Arguments::new().with("keep_nulls", Argument::Choice("yes".to_owned())),
        );
        assert!(refused.is_err(), "{id} took a string for a Boolean");
    }
}
