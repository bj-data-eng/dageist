//! The tables a case runs on, which are the sample tables the tables of allowed
//! combinations were measured on: every column has three rows, the columns of
//! the dtypes under test (`a`, `b`, `ra`, `rb`) hold a null in the middle one,
//! and the same tables without rows are the empty ones.
//!
//! The left table has `a`, of the dtype under test, `b`, of the dtype that stands for an argument,
//! and columns that give an expression something to test, group and order by: `f` (`Boolean`), `k`
//! (integers with a repeat), `g` (strings with a repeat), `h` (strings that group the first two
//! rows) and `u` (integers all different), and `key`, a column of the dtype a join key must have.
//! The other table has the same under the names `ra`, `rb`, `rf`, `rk`, `rg`, `rh`, so that an
//! expression evaluated against the wrong table finds no column.

use dageist_catalog::allowed::{Inner, Representative};
use dageist_engine_contract::Inputs;
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::{fixture_engine, polars_example_dtype};
use polars::prelude::{
    DataFrame, DataType, IdxCa, IntoLazy, IntoSeries, LazyFrame, ListChunked, NamedFrom, Series,
    StructChunked,
};

use super::structs::{FieldDtype, Fieldset, Structs};

/// The name of the column the join's `index`th key is paired with on the other
/// side, when a case pairs a key with a bare column: `key`, then `key2`, `key3`.
pub fn key_column(index: usize) -> String {
    if index == 0 {
        "key".to_owned()
    } else {
        format!("key{}", index + 1)
    }
}

/// The index of the column `name` as [`key_column`] names it, if it is one.
pub fn key_column_index(name: &str) -> Option<usize> {
    let digits = name.strip_prefix("key")?;
    if digits.is_empty() {
        return Some(0);
    }
    let number: usize = digits.parse().ok()?;
    (number >= 2 && key_column(number - 1) == name).then(|| number - 1)
}

/// The name of the connected table a join takes.
pub const OTHER: &str = "other";
/// The name of the connected table that has the schema of the left table, and its rows, which a
/// merge of sorted tables takes.
pub const SAME: &str = "same";
/// The name of the column a probe stands a value of some dtype in with.
pub const STAND_IN: &str = "p";

/// The name of the `index`th column that stands a value in: [`STAND_IN`], then
/// `p2`, `p3`.
pub fn stand_in_column(index: usize) -> String {
    if index == 0 {
        STAND_IN.to_owned()
    } else {
        format!("{STAND_IN}{}", index + 1)
    }
}
/// The name of the connected table a pivot takes its columns from.
pub const ON_COLUMNS: &str = "on_h";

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

/// The three rows of a column of `dtype`: a value, a null and a value. A string is a duration in
/// days, so it can offset a date.
fn column(dtype: Representative, name: &str) -> Series {
    match dtype {
        Representative::String => Series::new(name.into(), [Some("1d"), None, Some("2d")]),
        Representative::Boolean => Series::new(name.into(), [Some(true), None, Some(false)]),
        // The bytes of the sample's strings, which a cast reads back as those strings, and those
        // strings as categories, which the measured `Enum` holds.
        Representative::Binary | Representative::Categorical | Representative::Enum => {
            Series::new(name.into(), [Some("1d"), None, Some("2d")])
                .cast(&polars_example_dtype(dtype))
                .expect("strings cast to bytes and to categories")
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

/// A column of the struct of the fields `fields`, of three rows as every column is: the values of
/// each field, a null and the values again.
fn struct_of(fields: &Fieldset, name: &str) -> Series {
    let columns: Vec<Series> = fields
        .iter()
        .map(|field| match field.dtype() {
            FieldDtype::Scalar(inner) => column(inner.class(), field.name()),
            FieldDtype::List(inner) => column(Representative::List(*inner), field.name()),
            FieldDtype::Struct(inner) => struct_of(inner, field.name()),
        })
        .collect();
    StructChunked::from_series(name.into(), 3, columns.iter())
        .expect("fields of three rows make a struct")
        .into_series()
}

/// The column `name` of the class `class`: the struct of `fields` where it names them.
fn column_of(class: Representative, fields: Option<&Fieldset>, name: &str) -> Series {
    match (class, fields) {
        (Representative::Struct, Some(fields)) => struct_of(fields, name),
        _ => column(class, name),
    }
}

/// A column of lists of the dtype `inner`: of the two values that its own sample holds in the
/// first row, a null, and of the second value in the last, which is joined by the first where the
/// lists must be as long as one another, as an array's are.
fn list_of(inner: Inner, name: &str, equal_lengths: bool) -> Series {
    let values = column(inner.class(), "");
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

/// `dtype` as a column can hold it: a list whose inner dtype Polars has not resolved is a list of
/// nulls, for Polars panics making a column of the one it has not.
fn resolved(dtype: &DataType) -> DataType {
    match dtype {
        DataType::List(inner) => DataType::List(Box::new(match &**inner {
            DataType::Unknown(_) => DataType::Null,
            other => resolved(other),
        })),
        DataType::Array(inner, width) => DataType::Array(
            Box::new(match &**inner {
                DataType::Unknown(_) => DataType::Null,
                other => resolved(other),
            }),
            *width,
        ),
        other => other.clone(),
    }
}

/// The tables of one case, with rows and without.
pub struct Frames {
    /// The left table, with rows.
    pub rows: DataFrame,
    /// The left table, empty.
    pub empty: DataFrame,
    other_rows: DataFrame,
    other_empty: DataFrame,
    on_columns: DataFrame,
}

impl Frames {
    /// The tables with `a` of the class `receiver`, `b` of `argument`, the fields `structs` names
    /// for those that are structs, and a column for each of the dtypes `keys`, named by
    /// [`key_column`], all null.
    pub fn new(
        receiver: Representative,
        argument: Representative,
        structs: &Structs,
        keys: &[DataType],
    ) -> Self {
        Self::with_key(receiver, argument, structs, Some(keys))
    }

    /// The tables as [`Frames::new`] makes them, but with no key columns when
    /// `keys` is `None`: their dtypes are the join keys', which are known only
    /// when the join is run, so a prediction made before that does not know them.
    pub fn with_key(
        receiver: Representative,
        argument: Representative,
        structs: &Structs,
        keys: Option<&[DataType]>,
    ) -> Self {
        let side = |names: [&str; 6]| {
            let [a, b, f, k, g, h] = names;
            let mut columns = vec![
                column_of(receiver, structs.receiver.as_ref(), a).into(),
                column_of(argument, structs.argument.as_ref(), b).into(),
                Series::new(f.into(), [Some(true), Some(false), Some(true)]).into(),
                Series::new(k.into(), [1_i64, 1, 2]).into(),
                Series::new(g.into(), ["x", "y", "x"]).into(),
                Series::new(h.into(), ["x", "x", "y"]).into(),
                Series::new("u".into(), [1_i64, 2, 3]).into(),
            ];
            for (at, key) in keys.unwrap_or_default().iter().enumerate() {
                columns.push(
                    Series::full_null(key_column(at).as_str().into(), 3, &resolved(key)).into(),
                );
            }
            DataFrame::new(3, columns).expect("columns of three rows")
        };
        let rows = side(["a", "b", "f", "k", "g", "h"]);
        let other_rows = side(["ra", "rb", "rf", "rk", "rg", "rh"]);
        Self {
            empty: rows.clear(),
            other_empty: other_rows.clear(),
            rows,
            other_rows,
            on_columns: DataFrame::new(2, vec![Series::new("h".into(), ["x", "y"]).into()])
                .expect("a column of two rows"),
        }
    }

    /// Whether the column `name` of the left table, or of the other, holds a null in the row `row`;
    /// `None` for a name that is no column of either, or a row that is out of bounds.
    pub fn holds_a_null_at(&self, name: &str, row: usize) -> Option<bool> {
        let column = self
            .rows
            .column(name)
            .or_else(|_| self.other_rows.column(name))
            .ok()?;
        column.is_null().get(row)
    }

    /// The dtype of the column `name` of the left table, or of the other; `None` for a name that is
    /// no column of either.
    pub fn dtype_of(&self, name: &str) -> Option<&DataType> {
        self.rows
            .column(name)
            .or_else(|_| self.other_rows.column(name))
            .ok()
            .map(|column| column.dtype())
    }

    /// The same tables with a column of each class added to each, named by
    /// [`stand_in_column`] in order: values of the dtypes that a probe needs where
    /// the case's own tables have none, which Polars cannot fold as it can a
    /// literal.
    pub fn with_stand_ins(self, classes: &[Representative]) -> Self {
        let added: Vec<polars::prelude::Column> = classes
            .iter()
            .enumerate()
            .map(|(at, class)| column(*class, &stand_in_column(at)).into())
            .collect();
        let add = |frame: &DataFrame| {
            frame
                .hstack(&added)
                .expect("columns of three rows beside columns of three rows")
        };
        let rows = add(&self.rows);
        let other_rows = add(&self.other_rows);
        Self {
            empty: rows.clear(),
            other_empty: other_rows.clear(),
            rows,
            other_rows,
            on_columns: self.on_columns,
        }
    }

    /// The same tables with the rows `picks` names, of the left and of the other table, in that
    /// order and as often as they are named: a column keeps its dtype and its values, and a
    /// count that the data or the arguments decide, as the values that differ are or the first
    /// values are, is then no longer what three rows leave it by chance.
    pub fn picked(self, picks: &[u32]) -> Self {
        let indices = IdxCa::from_vec("".into(), picks.to_vec());
        let pick = |frame: &DataFrame| frame.take(&indices).expect("the rows named are there");
        Self {
            rows: pick(&self.rows),
            other_rows: pick(&self.other_rows),
            ..self
        }
    }

    /// The same tables with a null in the middle row of every column that holds none: the columns
    /// the expressions read for a test, a comparison or a length, which then give more than one
    /// value where the sample's rows leave them one.
    pub fn with_nulls(self) -> Self {
        let mask = polars::prelude::BooleanChunked::new("".into(), [true, false, true]);
        let nulled = |frame: &DataFrame| {
            let columns: Vec<polars::prelude::Column> = frame
                .columns()
                .iter()
                .map(|column| {
                    if column.null_count() > 0 {
                        return column.clone();
                    }
                    let series = column.as_materialized_series();
                    let nulls =
                        Series::full_null(series.name().clone(), series.len(), series.dtype());
                    series
                        .zip_with(&mask, &nulls)
                        .expect("a column and its nulls are of one dtype")
                        .into()
                })
                .collect();
            DataFrame::new(frame.height(), columns).expect("columns of the rows they had")
        };
        let rows = nulled(&self.rows);
        let other_rows = nulled(&self.other_rows);
        Self {
            empty: rows.clear(),
            other_empty: other_rows.clear(),
            rows,
            other_rows,
            ..self
        }
    }

    /// The same tables with the other table as the one a step starts from, for
    /// an expression that a join's `right_on` holds, which reads that table's
    /// columns.
    pub fn other_as_left(&self) -> Self {
        Self {
            rows: self.other_rows.clone(),
            empty: self.other_empty.clone(),
            other_rows: self.rows.clone(),
            other_empty: self.empty.clone(),
            on_columns: self.on_columns.clone(),
        }
    }

    /// What the steps' table arguments name: the other table, with rows or
    /// without, and the values a pivot makes columns for.
    pub fn inputs(&self, empty: bool) -> Inputs {
        let mut inputs = Inputs::new();
        for (name, node) in [(OTHER, "Other"), (SAME, "Same"), (ON_COLUMNS, "Columns")] {
            let table = self.table(name, empty).expect("a table the steps name");
            inputs
                .add_frame(name, node, &fixture_engine().frame_from_lazy(table))
                .expect("an input");
        }
        inputs
    }

    /// Every table a case is run on or connected to: the left table with rows and without, the
    /// other table with rows and without, and the values a pivot makes columns for.
    pub fn held(&self) -> [&DataFrame; 5] {
        [
            &self.rows,
            &self.empty,
            &self.other_rows,
            &self.other_empty,
            &self.on_columns,
        ]
    }

    /// The connected table `name`, with rows or without, as [`inputs`](Self::inputs) connects it,
    /// for a step that is built without the engine.
    pub fn table(&self, name: &str, empty: bool) -> Option<LazyFrame> {
        match name {
            OTHER if empty => Some(self.other_empty.clone().lazy()),
            OTHER => Some(self.other_rows.clone().lazy()),
            SAME if empty => Some(self.empty.clone().lazy()),
            SAME => Some(self.rows.clone().lazy()),
            ON_COLUMNS => Some(self.on_columns.clone().lazy()),
            _ => None,
        }
    }
}

/// The class of the column `name` of the left or the other table, which the
/// case's `a` and `b` give; `None` for a name that is no column of either.
pub fn column_class(
    name: &str,
    receiver: Representative,
    argument: Representative,
) -> Option<Representative> {
    Some(match name {
        "a" | "ra" => receiver,
        "b" | "rb" => argument,
        "f" | "rf" => Representative::Boolean,
        "k" | "rk" | "u" => Representative::Int64,
        "g" | "rg" | "h" | "rh" => Representative::String,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use polars::prelude::{DataType, UnknownKind};

    use super::*;

    #[test]
    fn a_key_column_of_every_dtype_a_key_may_have_is_made_of_nulls() {
        // The dtypes of a join's keys are what Polars gives them, and a list of strings is one:
        // making the column of nulls of such a dtype must not end the process. A dtype that Polars
        // has not resolved, at any depth of lists and arrays, is a list of nulls.
        let unknown = || DataType::Unknown(UnknownKind::Any);
        let list = |inner: DataType| DataType::List(Box::new(inner));
        let array = |inner: DataType, width: usize| DataType::Array(Box::new(inner), width);
        let keys = [
            (list(DataType::String), list(DataType::String)),
            (list(DataType::Boolean), list(DataType::Boolean)),
            (list(DataType::Float32), list(DataType::Float32)),
            (list(DataType::Null), list(DataType::Null)),
            (list(unknown()), list(DataType::Null)),
            (list(list(DataType::String)), list(list(DataType::String))),
            (list(list(unknown())), list(list(DataType::Null))),
            (array(unknown(), 2), array(DataType::Null, 2)),
            (array(list(unknown()), 2), array(list(DataType::Null), 2)),
            (list(array(unknown(), 3)), list(array(DataType::Null, 3))),
            (list(DataType::Int64), list(DataType::Int64)),
            (array(DataType::Int64, 2), array(DataType::Int64, 2)),
            (DataType::String, DataType::String),
            (DataType::Null, DataType::Null),
        ];
        let asked: Vec<DataType> = keys.iter().map(|(asked, _)| asked.clone()).collect();
        let frames = Frames::new(
            Representative::Int64,
            Representative::Int64,
            &Structs::default(),
            &asked,
        );
        for (at, (asked, made)) in keys.iter().enumerate() {
            let column = frames.rows.column(&key_column(at)).expect("a key column");
            assert_eq!(column.dtype(), made, "{asked:?}");
            assert_eq!(column.null_count(), 3, "{asked:?}");
        }
    }

    #[test]
    fn a_struct_column_has_the_fields_a_case_names_and_the_rows_every_column_has() {
        use super::super::structs::{Field, FieldDtype, Fieldset};
        let inner =
            Fieldset::new(vec![Field::new("p", FieldDtype::Scalar(Inner::Date))]).expect("fields");
        let sets = [
            Fieldset::new(vec![]).expect("no fields"),
            Fieldset::new(vec![Field::new("only", FieldDtype::List(Inner::Float32))])
                .expect("fields"),
            Fieldset::new(vec![
                Field::new("k", FieldDtype::Scalar(Inner::DatetimeZoned)),
                Field::new("n", FieldDtype::Struct(inner)),
                Field::new("z", FieldDtype::Scalar(Inner::Null)),
                Field::new("d", FieldDtype::Scalar(Inner::Decimal)),
            ])
            .expect("fields"),
        ];
        for set in sets {
            let structs = Structs {
                receiver: Some(set.clone()),
                argument: Some(set.clone()),
            };
            let frames = Frames::new(
                Representative::Struct,
                Representative::Struct,
                &structs,
                &[DataType::Int64],
            );
            for name in ["a", "b", "ra", "rb"] {
                let column = frames.dtype_of(name).expect("a column");
                assert_eq!(column, &set.dtype(), "{name}");
            }
            assert_eq!(frames.rows.height(), 3);
            assert_eq!(frames.empty.height(), 0);
            assert_eq!(
                frames.empty.column("a").expect("a column").dtype(),
                &set.dtype()
            );
            // The walk reads the same fields from the schema as the case names.
            let walked = dageist_editor::allowed::Fields::of_dtype(&from_polars_dtype(
                frames.rows.schema().get("a").expect("a column"),
            ))
            .expect("a struct");
            assert_eq!(walked.names().count(), set.len());
        }
        // A struct column that names no fields has the struct the tables measured.
        let measured = Frames::new(
            Representative::Struct,
            Representative::Int8,
            &Structs::default(),
            &[],
        );
        assert_eq!(
            measured.dtype_of("a"),
            Some(&polars_example_dtype(Representative::Struct))
        );
    }

    #[test]
    fn tables_with_nulls_hold_one_in_every_column_and_keep_their_dtypes() {
        let frames = Frames::new(
            Representative::String,
            Representative::Boolean,
            &Structs::default(),
            &[DataType::Int64],
        )
        .with_nulls();
        for table in [&frames.rows, &frames.other_rows] {
            assert_eq!(table.height(), 3);
            for column in table.columns() {
                assert!(column.null_count() >= 1, "{}", column.name());
            }
        }
        let h = frames.rows.column("h").expect("a column");
        assert_eq!(h.null_count(), 1);
        assert_eq!(h.dtype(), &DataType::String);
        assert_eq!(frames.empty.height(), 0);
        assert_eq!(frames.empty.width(), frames.rows.width());
    }

    #[test]
    fn rows_picked_keep_the_columns_their_dtypes_and_their_values() {
        let frames = Frames::new(
            Representative::Date,
            Representative::Int8,
            &Structs::default(),
            &[DataType::Int64],
        )
        .picked(&[0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2]);
        for table in [&frames.rows, &frames.other_rows] {
            assert_eq!(table.height(), 12);
        }
        assert_eq!(frames.empty.height(), 0);
        let k = frames.rows.column("k").expect("a column");
        assert_eq!(k.n_unique().expect("the values that differ"), 2);
        let a = frames.rows.column("a").expect("a column");
        assert_eq!(a.dtype(), &polars_example_dtype(Representative::Date));
        assert_eq!(a.null_count(), 4);
        let tied = Frames::new(
            Representative::Date,
            Representative::Int8,
            &Structs::default(),
            &[],
        )
        .picked(&[1, 2, 1, 2]);
        let u = tied.rows.column("u").expect("a column");
        assert_eq!(u.n_unique().expect("the values that differ"), 2);
    }
}
