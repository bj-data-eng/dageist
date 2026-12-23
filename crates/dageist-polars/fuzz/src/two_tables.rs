//! The axes of a step on two tables: the dtypes a column of either table may have, and the tables
//! that hold them. The rows of each table are [`table_rows`](crate::axes::table_rows), an axis
//! named for the table, and Polars' engines are [`engines`](crate::axes::engines).

use std::collections::BTreeMap;

use dageist_fuzz::grid::{Choices, Scale};
use polars::prelude::{
    Column as FrameColumn, DataFrame, DataType, FrozenCategories, IntoSeries, ListChunked,
    NamedFrom, Series, StructChunked, TimeUnit, TimeZone,
};

use crate::world::{Column, World};

/// What a quick run keeps one column of, for the columns of two tables.
const KEPT_OF_TWO_TABLES: &str = "dtype group of class, of the elements of a list or an array, and \
     every dtype with no class, with each `Datetime`, `Duration` and `Decimal` dtype of its own";

/// What a quick run keeps one pair of, for the pairs of columns of two tables.
const KEPT_OF_TWO_TABLES_PAIRED: &str = "pair of the columns a quick run keeps of two tables: one \
     of each dtype group of class, of the elements of a list or an array, and of every dtype with \
     no class, with each `Datetime`, `Duration` and `Decimal` dtype of its own";

/// What tells two dtypes of a pair apart, beyond what tells the columns of one table apart: the
/// time unit and time zone of a `Datetime`, the time unit of a `Duration` and the precision and
/// scale of a `Decimal`, which a supertype reads.
fn kept_as(column: &Column) -> String {
    match column.dtype {
        DataType::Datetime(..) | DataType::Duration(_) | DataType::Decimal(..) => {
            column.label.clone()
        }
        _ => column.dtype_group(),
    }
}

/// A column of a dtype, and the kind of which a quick run keeps one.
#[derive(Clone)]
struct OfADtype {
    series: Series,
    kind: String,
}

/// One column of every dtype a step on two tables crosses, under its label: the columns of the
/// world, and the dtypes that differ from one of them only in a time zone, the width of an
/// `Array`, the fields of a `Struct` or the categories of an `Enum`. Each has three rows: a value,
/// a null and another value.
fn every_dtype(name: &'static str) -> Choices<OfADtype> {
    let world = World::get();
    let mut axis = world.columns(name).map(|column| OfADtype {
        series: world
            .frame()
            .column(&column.name)
            .expect("a column of the world")
            .as_materialized_series()
            .clone(),
        kind: kept_as(&column),
    });
    for (label, series) in beside_a_column_of_the_world() {
        axis = axis.with(
            label,
            OfADtype {
                series,
                kind: label.to_owned(),
            },
        );
    }
    axis
}

/// One column of each dtype a step on two tables crosses, as an axis named `name`, which a quick
/// run thins as [`KEPT_OF_TWO_TABLES`] says. A grid gives each the name it has in its table.
#[must_use]
pub fn dtypes(name: &'static str) -> Choices<Series> {
    every_dtype(name)
        .one_of_each(Scale::of_run(), KEPT_OF_TWO_TABLES, |_, held| {
            held.kind.clone()
        })
        .map(|held| held.series)
}

/// The dtypes of the columns that differ from one of the world only in what a pair reads.
fn beside_a_column_of_the_world() -> Vec<(&'static str, Series)> {
    let integers = |name: &str| Series::new(name.into(), [Some(1_i64), None, Some(3)]);
    let strings = || Series::new("y".into(), [Some("a"), None, Some("c")]);
    let structure = |fields: &[Series]| {
        StructChunked::from_series("s".into(), 3, fields.iter())
            .expect("fields of three rows")
            .into_series()
    };
    let cast = |series: Series, dtype: DataType| series.cast(&dtype).expect("a cast of the rows");
    let zoned = DataType::Datetime(
        TimeUnit::Microseconds,
        TimeZone::opt_try_new(Some("Europe/Paris")).expect("a time zone"),
    );
    let arrays = ListChunked::from_iter([
        Some(Series::new("".into(), [1_i64, 3, 5])),
        None,
        Some(Series::new("".into(), [5_i64, 3, 1])),
    ])
    .into_series();
    let lists_of_structs = ListChunked::from_iter([
        Some(structure(&[integers("z")])),
        None,
        Some(structure(&[integers("z")])),
    ])
    .into_series();
    vec![
        ("Datetime(us, Europe/Paris)", cast(integers("d"), zoned)),
        (
            "Array(Int64, 3)",
            cast(arrays, DataType::Array(Box::new(DataType::Int64), 3)),
        ),
        ("Struct(z: Int64)", structure(&[integers("z")])),
        (
            "Struct(x: Int64, y: String, z: Int64)",
            structure(&[integers("x"), strings(), integers("z")]),
        ),
        (
            "Struct(y: String, x: Int64)",
            structure(&[strings(), integers("x")]),
        ),
        ("List(Struct(z: Int64))", lists_of_structs),
        (
            "Enum of other categories",
            cast(
                Series::new("e".into(), [Some("1"), None, Some("3")]),
                DataType::from_frozen_categories(
                    FrozenCategories::new(["3", "1"]).expect("distinct categories"),
                ),
            ),
        ),
    ]
}

/// What the labels of [`dtype_pairs`] begin with where the two dtypes are not one.
pub const UNEQUAL: &str = "unequal: ";

/// The label [`dtype_pairs`] gives the pair of the dtypes labelled `left` and `right`, which are
/// one dtype where `left` and `right` are one label.
#[must_use]
pub fn pair_label(left: &str, right: &str) -> String {
    if left == right {
        left.to_owned()
    } else {
        format!("{UNEQUAL}{left} beside {right}")
    }
}

/// Every pair of the dtypes of [`dtypes`], the column of the first table and that of the second,
/// as an axis named `name`, which a quick run thins as [`KEPT_OF_TWO_TABLES_PAIRED`] says. A pair
/// of one dtype is labelled by the dtype, and any other by both, so that a line can name the pairs
/// of unequal dtypes by [`UNEQUAL`].
#[must_use]
pub fn dtype_pairs(name: &'static str) -> Choices<(Series, Series)> {
    let held = every_dtype(name);
    let mut axis = Choices::new(name);
    let mut kinds: BTreeMap<String, (String, String)> = BTreeMap::new();
    for (left, first) in held.iter() {
        for (right, second) in held.iter() {
            let label = if first.series.dtype() == second.series.dtype() {
                pair_label(left, left)
            } else {
                pair_label(left, right)
            };
            // Two columns of one dtype, such as the column of empty lists beside that of lists of
            // integers, are the one pair of the dtype.
            if kinds.contains_key(&label) {
                continue;
            }
            kinds.insert(label.clone(), (first.kind.clone(), second.kind.clone()));
            axis = axis.with(label, (first.series.clone(), second.series.clone()));
        }
    }
    for left_out in held.left_out() {
        axis = axis.leave_out(left_out.label.clone(), left_out.reason.clone());
    }
    axis.one_of_each(Scale::of_run(), KEPT_OF_TWO_TABLES_PAIRED, |label, _| {
        kinds[label].clone()
    })
}

/// The table of the columns `columns`, each under the name it is paired with.
///
/// # Panics
///
/// When the columns are not of one height, or two have one name.
#[must_use]
pub fn table(columns: &[(&str, &Series)]) -> DataFrame {
    let height = columns.first().map_or(0, |(_, series)| series.len());
    let columns: Vec<FrameColumn> = columns
        .iter()
        .map(|(name, series)| (*series).clone().with_name((*name).into()).into())
        .collect();
    DataFrame::new(height, columns).expect("columns of one height and distinct names")
}
