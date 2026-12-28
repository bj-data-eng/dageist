//! The sample tables the combinations are run on.
//!
//! Every column has three rows with a null among them, so a combination is run on values and on a
//! null; the same tables without rows are the empty ones. The left table has the column
//! under test (`a`), the column that stands for an argument (`b`), and columns that give an
//! expression something to group, order and test by: `k` (integers, with a repeat), `f`
//! (`Boolean`), `g` (strings, with a repeat), `h` (strings that group the first two rows), `u`
//! (integers all different, which a join with any `how` can be made on) and `key` (a column of the
//! dtype a join key must have). The other table has the same, under the names `ra`, `rb`, `rf`,
//! `rk` and `key`, so that an expression evaluated against the wrong table finds no column.
//!
//! An entry of which Polars would refuse a dtype on the values of these rows names the rows that
//! it is measured on in [`OWN_ROWS`]: rows of the column under test, `a` and `ra`, or of the
//! column that stands for its argument, `b` and `rb`, or one value of the column under test. Every
//! line of the entry is measured on them.

use dageist_polars::polars_types::polars_example_dtype;

use std::sync::LazyLock;

use polars::prelude::{
    DataFrame, DataType, Expr, IntoLazy, IntoSeries, LazyFrame, ListChunked, NamedFrom, Series,
    StructChunked,
};

use dageist_catalog::allowed::{Inner, Representative};

/// How many rows the sample's tables have.
pub(super) const SAMPLE_ROWS: usize = 3;

fn ints(name: &str) -> Series {
    Series::new(name.into(), [Some(1_i64), None, Some(3)])
}

fn integer_list(values: [Option<&[i64]>; 3], name: &str) -> Series {
    ListChunked::from_iter(
        values
            .into_iter()
            .map(|row| row.map(|row| Series::new("".into(), row))),
    )
    .into_series()
    .with_name(name.into())
}

/// The three rows of a column of `dtype`, named `name`: a value, a null and a value. A string is a
/// duration in days, so it is fit to offset a date by.
pub(super) fn series(dtype: Representative, name: &str) -> Series {
    static MADE: LazyLock<Vec<Series>> = LazyLock::new(|| {
        Representative::ALL
            .into_iter()
            .map(|dtype| made(dtype, "values"))
            .collect()
    });
    let at = Representative::ALL
        .iter()
        .position(|known| *known == dtype)
        .expect("a representative dtype is one of them");
    MADE[at].clone().with_name(name.into())
}

fn made(dtype: Representative, name: &str) -> Series {
    match dtype {
        Representative::String => Series::new(name.into(), [Some("1d"), None, Some("2d")]),
        Representative::Boolean => Series::new(name.into(), [Some(true), None, Some(false)]),
        // The bytes of the sample's strings, which a cast reads back as those strings.
        Representative::Binary => Series::new(name.into(), [Some("1d"), None, Some("2d")])
            .cast(&polars_example_dtype(dtype))
            .expect("strings cast to bytes"),
        // The strings of the sample, which the categories of the measured `Enum` hold.
        Representative::Categorical | Representative::Enum => {
            Series::new(name.into(), [Some("1d"), None, Some("2d")])
                .cast(&polars_example_dtype(dtype))
                .expect("strings cast to categories")
        }
        Representative::Null => Series::new_null(name.into(), 3),
        Representative::List(Inner::Int64) => {
            integer_list([Some(&[1, 2][..]), None, Some(&[3][..])], name)
        }
        Representative::List(Inner::String) => ListChunked::from_iter([
            Some(Series::new("".into(), ["a", "b"])),
            None,
            Some(Series::new("".into(), ["c"])),
        ])
        .into_series()
        .with_name(name.into()),
        Representative::Struct => StructChunked::from_series(
            name.into(),
            3,
            [
                ints("x"),
                Series::new("y".into(), [Some("a"), None, Some("c")]),
            ]
            .iter(),
        )
        .expect("two columns of three rows make a struct")
        .into_series(),
        Representative::Array(Inner::Int64) => {
            integer_list([Some(&[1, 2][..]), None, Some(&[3, 4][..])], name)
                .cast(&polars_example_dtype(dtype))
                .expect("lists of two cast to an array of two")
        }
        Representative::List(inner) => list_of(inner, name, false),
        Representative::Array(inner) => list_of(inner, name, true)
            .cast(&polars_example_dtype(dtype))
            .unwrap_or_else(|error| panic!("lists of two cast to {dtype}: {error}")),
        other => ints(name)
            .cast(&polars_example_dtype(other))
            .unwrap_or_else(|error| panic!("integers cast to {other}: {error}")),
    }
}

/// What an entry names of the rows that it is measured on.
#[derive(Clone, Copy)]
enum Own {
    /// The column `a` of the class holds these rows.
    Rows(Representative, fn() -> Series),
    /// The column `a` holds no null, whatever its class is.
    ReceiverWithoutNulls,
    /// The column `b`, the key of the call, holds no null, whatever its class is.
    KeyWithoutNulls,
    /// The column `a` of lists holds lists of one value.
    ListsOfOneValue,
    /// The entry follows the first value of the column `a`, so that it follows one value on each
    /// table, the empty one too, where the first value is a null.
    OneValue,
}

/// The one place where an entry names the rows that it is measured on, where the sample's own
/// would be refused by their values alone: the tables say what Polars takes of the dtypes, and
/// what it refuses of a value is for the grids.
const OWN_ROWS: &[(&str, Own)] = &[
    // Polars refuses a value of the wrong JSON kind at execution, and the sample's strings are no
    // JSON. Every dtype that `json_decode` takes accepts the JSON `null`.
    (
        "Expr.str.json_decode",
        Own::Rows(Representative::String, || {
            Series::new("a".into(), [Some("null"), None, Some("null")])
        }),
    ),
    // Polars refuses at execution a value that is not in the encoding, where `strict` is true,
    // and the sample's `1d` is no base64. Each value here is in `hex` and in `base64`.
    (
        "Expr.str.decode",
        Own::Rows(Representative::String, || {
            Series::new("a".into(), [Some("abcd"), None, Some("1234")])
        }),
    ),
    (
        "Expr.bin.decode",
        Own::Rows(Representative::Binary, || {
            Series::new("a".into(), [Some("abcd"), None, Some("1234")])
                .cast(&polars_example_dtype(Representative::Binary))
                .expect("strings cast to bytes")
        }),
    ),
    // Where a null stands before a value, Polars gives a linear `interpolate` of a `Boolean` rows
    // of another dtype than its schema, such as in the run of the tables, which refuse them, and
    // panics on `interpolate` of a `String` by `nearest`. It takes a column with no null.
    ("Expr.interpolate", Own::ReceiverWithoutNulls),
    // Polars refuses a null in the key of `interpolate_by` where the values hold a null.
    ("Expr.interpolate_by", Own::KeyWithoutNulls),
    // Polars refuses `item` of another number of values than one.
    ("Expr.item", Own::OneValue),
    // Polars refuses `list.item` of a sub-list of another number of values than one.
    ("Expr.list.item", Own::ListsOfOneValue),
];

/// What the entry `entry` names of the rows that it is measured on.
fn own_of(entry: &str) -> impl Iterator<Item = Own> + '_ {
    OWN_ROWS
        .iter()
        .filter(move |(held, _)| *held == entry)
        .map(|(_, own)| *own)
}

/// What the entry `entry` follows where it follows `root`: the first value of it where the entry
/// names [`Own::OneValue`].
pub(super) fn followed(entry: &str, root: Expr) -> Expr {
    if own_of(entry).any(|own| matches!(own, Own::OneValue)) {
        root.first()
    } else {
        root
    }
}

/// The rows of `column` with the first value where the null is: the first value twice and the last.
fn without_the_null(column: &Series) -> Series {
    let mut held = column.slice((0_usize, 1));
    for at in [0_usize, 2] {
        held.append(&column.slice((at, 1)))
            .expect("rows of one column");
    }
    held
}

/// The lists of one value that the column `name` of the class `receiver` holds, where the class is
/// a list: the first value of the inner dtype, a null and the last.
fn lists_of_one_value(receiver: Representative, name: &str) -> Option<Series> {
    let Representative::List(inner) = receiver else {
        return None;
    };
    let values = made(inner.class(), "");
    let one = |at: usize| Some(values.slice((at, 1)));
    Some(
        ListChunked::from_iter([one(0), None, one(2)])
            .into_series()
            .with_name(name.into()),
    )
}

/// A column of lists of the dtype `inner`: of the two values that its own sample holds in the
/// first row, a null, and of the second value in the last, which is joined by the first where the
/// lists must be as long as one another, as an array's are.
fn list_of(inner: Inner, name: &str, equal_lengths: bool) -> Series {
    let values = made(inner.class(), "");
    let (first, second) = (values.slice((0_usize, 1)), values.slice((2_usize, 1)));
    let mut both = first.clone();
    both.append(&second)
        .expect("two values of one dtype are appended");
    let mut last = second.clone();
    if equal_lengths {
        last.append(&first)
            .expect("two values of one dtype are appended");
    }
    ListChunked::from_iter([Some(both), None, Some(last)])
        .into_series()
        .with_name(name.into())
}

fn values_of(name: &str) -> DataFrame {
    DataFrame::new(2, vec![Series::new(name.into(), ["x", "y"]).into()])
        .expect("a column of two rows")
}

/// The tables a combination is run on, with rows and without.
pub(super) struct Frames {
    /// The left table, with rows.
    pub rows: DataFrame,
    /// The left table, empty.
    pub empty: DataFrame,
    /// The other table, with rows.
    pub other_rows: DataFrame,
    /// The other table, empty.
    pub other_empty: DataFrame,
    /// The values a pivot on `g` makes columns for.
    pub on_g: DataFrame,
    /// The values a pivot on `h` makes columns for.
    pub on_h: DataFrame,
}

impl Frames {
    /// The tables with `a` of the dtype `receiver`, `b` of `argument`, and a
    /// `key` column of the dtype `key`, all null.
    pub(super) fn new(receiver: Representative, argument: Representative, key: &DataType) -> Self {
        let side = |names: [&str; 6], key_column: Series| {
            let [a, b, f, k, g, h] = names;
            DataFrame::new(
                3,
                vec![
                    series(receiver, a).into(),
                    series(argument, b).into(),
                    Series::new(f.into(), [Some(true), Some(false), Some(true)]).into(),
                    Series::new(k.into(), [1_i64, 1, 2]).into(),
                    Series::new(g.into(), ["x", "y", "x"]).into(),
                    Series::new(h.into(), ["x", "x", "y"]).into(),
                    key_column.into(),
                    Series::new("u".into(), [1_i64, 2, 3]).into(),
                ],
            )
            .expect("columns of three rows")
        };
        let key_of = |name: &str| Series::full_null(name.into(), 3, key);
        let rows = side(["a", "b", "f", "k", "g", "h"], key_of("key"));
        let other_rows = side(["ra", "rb", "rf", "rk", "rg", "rh"], key_of("key"));
        Self {
            empty: rows.clear(),
            other_empty: other_rows.clear(),
            rows,
            other_rows,
            on_g: values_of("g"),
            on_h: values_of("h"),
        }
    }

    /// These tables with the columns that the entry `entry` names in [`OWN_ROWS`], after a
    /// receiver of the class `receiver` beside an argument of the class `argument`: `a` or `b`, and
    /// `ra` or `rb` of the other table, which a join's right key reads for them.
    ///
    /// # Panics
    ///
    /// Where the rows the entry names are not as many as the sample's.
    pub(super) fn measuring(
        mut self,
        entry: &str,
        receiver: Representative,
        argument: Representative,
    ) -> Self {
        for own in own_of(entry) {
            let (column, rows) = match own {
                Own::Rows(class, rows) if class == receiver => ("a", rows()),
                Own::ReceiverWithoutNulls => ("a", without_the_null(&series(receiver, "a"))),
                Own::KeyWithoutNulls => ("b", without_the_null(&series(argument, "b"))),
                Own::ListsOfOneValue => match lists_of_one_value(receiver, "a") {
                    Some(lists) => ("a", lists),
                    None => continue,
                },
                Own::Rows(..) | Own::OneValue => continue,
            };
            for (table, name) in [
                (&mut self.rows, column.to_owned()),
                (&mut self.other_rows, format!("r{column}")),
            ] {
                table
                    .with_column(rows.clone().with_name(name.as_str().into()).into())
                    .expect("a column of as many rows as the sample's");
            }
            self.empty = self.rows.clear();
            self.other_empty = self.other_rows.clear();
        }
        self
    }

    /// The left table as a lazy frame, with rows or without.
    pub(super) fn left(&self, empty: bool) -> LazyFrame {
        if empty { &self.empty } else { &self.rows }.clone().lazy()
    }

    /// The other table as a lazy frame, with rows or without.
    pub(super) fn other(&self, empty: bool) -> LazyFrame {
        if empty {
            &self.other_empty
        } else {
            &self.other_rows
        }
        .clone()
        .lazy()
    }
}

#[cfg(test)]
mod tests {
    use polars::prelude::{DataFrame, DataType, Series, col};

    use dageist_catalog::allowed::{Inner, Representative};

    use super::{Frames, followed};

    fn frames(entry: &str, receiver: Representative, argument: Representative) -> Frames {
        Frames::new(receiver, argument, &DataType::Int64).measuring(entry, receiver, argument)
    }

    fn column(table: &DataFrame, name: &str) -> Series {
        table
            .column(name)
            .expect("the table has the column")
            .as_materialized_series()
            .clone()
    }

    /// The number of values of each row of a column of lists, or `None` for a null row.
    fn lengths(lists: &Series) -> Vec<Option<usize>> {
        let lists = lists.list().expect("lists");
        (0..lists.len())
            .map(|row| lists.get_as_series(row).map(|values| values.len()))
            .collect()
    }

    /// Each entry that names rows is measured on them, on the left table and on the other one, and
    /// an entry that names none on the sample's rows.
    #[test]
    fn an_entry_is_measured_on_the_rows_that_it_names() {
        use Representative::{Boolean, Date, Int64, List, String};
        let plain = frames("Expr.first", Boolean, Date);
        assert_eq!(column(&plain.rows, "a").null_count(), 1);
        assert_eq!(column(&plain.rows, "b").null_count(), 1);

        for receiver in [Boolean, String, List(Inner::Int64)] {
            let interpolated = frames("Expr.interpolate", receiver, receiver);
            for (table, name) in [(&interpolated.rows, "a"), (&interpolated.other_rows, "ra")] {
                assert_eq!(column(table, name).null_count(), 0, "{receiver} {name}");
            }
            assert_eq!(
                column(&interpolated.rows, "b").null_count(),
                1,
                "{receiver}"
            );
            assert_eq!(interpolated.empty.height(), 0);
        }

        let by = frames("Expr.interpolate_by", Int64, Date);
        assert_eq!(column(&by.rows, "a").null_count(), 1);
        assert_eq!(column(&by.rows, "b").null_count(), 0);
        assert_eq!(column(&by.other_rows, "rb").null_count(), 0);

        let item = frames("Expr.list.item", List(Inner::String), List(Inner::String));
        assert_eq!(lengths(&column(&item.rows, "a")), [Some(1), None, Some(1)]);
        assert_eq!(
            lengths(&column(&item.other_rows, "ra")),
            [Some(1), None, Some(1)]
        );

        let decoded = frames("Expr.str.json_decode", String, String);
        assert_eq!(
            column(&decoded.rows, "a").str().expect("strings").get(0),
            Some("null")
        );
    }

    /// `item` follows one value of the column on each table, the empty one too.
    #[test]
    fn item_follows_one_value_on_each_table() {
        let frames = frames("Expr.item", Representative::Int64, Representative::Int64);
        for table in [frames.left(false), frames.left(true)] {
            let out = table
                .select([followed("Expr.item", col("a")).alias("out")])
                .collect()
                .expect("the first value");
            assert_eq!(out.height(), 1);
        }
        let out = frames
            .left(false)
            .select([followed("Expr.first", col("a")).alias("out")])
            .collect()
            .expect("the column");
        assert_eq!(out.height(), 3, "another entry follows the column");
    }
}
