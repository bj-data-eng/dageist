//! The one table every grid runs on: a column of every class the tables know and of every dtype
//! they have no class of, three rows each, the middle one a null, with a few columns to group, key
//! and test by, and the table a join takes, which holds the same under other names.
//!
//! A class or dtype that no column can be made of is left out of the axis of columns, with why.

use crate::polars_example_dtype;
use std::sync::LazyLock;

use dageist_catalog::allowed::{Inner, Representative};
use dageist_fuzz::grid::{Choices, LeftOut, Scale};
use dageist_polars::polars_types::from_polars_dtype;
use polars::prelude::{
    CategoricalPhysical, Categories, Column as FrameColumn, DataFrame, DataType, FrozenCategories,
    IntoSeries, ListChunked, NamedFrom, Series, StructChunked, TimeUnit, TimeZone,
};

/// A column of the world.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// What the column is called in a label: the class's name, or the dtype's.
    pub label: String,
    /// Its name in the table.
    pub name: String,
    pub dtype: DataType,
    /// The class the tables read it as, where they have one.
    pub class: Option<Representative>,
}

impl Column {
    /// The name of the column of the same dtype in the table a join takes.
    #[must_use]
    pub fn other_name(&self) -> String {
        format!("r{}", self.name)
    }

    /// How deep the dtype nests: 0 for a scalar, 1 for a list or an array of one, 2 for a list of
    /// lists. A struct counts as a scalar.
    #[must_use]
    pub fn depth(&self) -> usize {
        fn depth(dtype: &DataType) -> usize {
            match dtype {
                DataType::List(inner) | DataType::Array(inner, _) => 1 + depth(inner),
                _ => 0,
            }
        }
        depth(&self.dtype)
    }

    /// The group of the column a quick run keeps one of: the dtype group of its class, as
    /// [`dtype_group_of_run`](crate::axes::dtype_group_of_run) says, that of a list or an array by
    /// the dtype group of its inner dtype, and its own label where the tables have no class of
    /// its dtype.
    #[must_use]
    pub fn dtype_group(&self) -> String {
        match self.class {
            Some(Representative::List(inner)) => {
                format!(
                    "a list of {}",
                    crate::axes::dtype_group_of_run(inner.class())
                )
            }
            Some(Representative::Array(inner)) => {
                format!(
                    "an array of {}",
                    crate::axes::dtype_group_of_run(inner.class())
                )
            }
            Some(class) => crate::axes::dtype_group_of_run(class).to_owned(),
            None => self.label.clone(),
        }
    }
}

/// What a quick run keeps one column of, as [`Column::dtype_group`] says.
pub const DTYPE_GROUP_OF_COLUMN: &str = "dtype group of class, each Datetime class its own and \
     `Categorical` with `Enum`, of the elements of a list or an array, and every dtype with no \
     class";

/// The name of the column `label`: `c_` and the label, with what a name cannot hold made `_`.
#[must_use]
pub fn name_of(label: &str) -> String {
    format!(
        "c_{}",
        label
            .replace(['(', ')', ',', '\'', ' '], "_")
            .replace('μ', "u")
    )
}

/// Three values of the dtype of `class`, named `name`: one, a null and another, where they can be
/// made of integers, and of the strings `"1"` and `"3"` for `Binary`, `Categorical` and `Enum`. A
/// list or an array holds `[1, 3]`, a null and `[3]` (an array `[3, 1]`), and a struct `{x: 1, y:
/// "a"}`, a null and `{x: 3, y: "c"}`. A list or an array of `Struct` holds the structs
/// `{x: 1, y: "a"}` and `{x: 3, y: "c"}` where the others hold `1` and `3`.
#[must_use]
pub fn values_of(class: Representative, name: &str) -> Option<Series> {
    if let Some(inner) = class.element() {
        let is_array = matches!(class, Representative::Array(_));
        let rows: [Option<Vec<i64>>; 3] = [
            Some(vec![1, 3]),
            None,
            Some(if is_array { vec![3, 1] } else { vec![3] }),
        ];
        let lists = match inner {
            Inner::Null => ListChunked::from_iter(
                rows.map(|row| row.map(|row| Series::new_null("".into(), row.len()))),
            ),
            // No integer casts to a `Binary` in a list, and an integer casts to a `Categorical`
            // or an `Enum` by its code, so their values are made of strings.
            Inner::Binary | Inner::Categorical | Inner::Enum => {
                ListChunked::from_iter(rows.map(|row| {
                    row.map(|row| {
                        let strings: Vec<String> = row.iter().map(ToString::to_string).collect();
                        Series::new("".into(), strings)
                    })
                }))
            }
            Inner::Struct => ListChunked::from_iter(rows.map(|row| row.map(|row| structs(&row)))),
            _ => ListChunked::from_iter(rows.map(|row| row.map(|row| Series::new("".into(), row)))),
        };
        return lists
            .into_series()
            .with_name(name.into())
            .cast(&polars_example_dtype(class))
            .ok();
    }
    match class {
        Representative::Struct => {
            let fields = [
                Series::new("x".into(), [Some(1_i64), None, Some(3)]),
                Series::new("y".into(), [Some("a"), None, Some("c")]),
            ];
            StructChunked::from_series(name.into(), 3, fields.iter())
                .ok()
                .map(IntoSeries::into_series)
        }
        Representative::Null => Some(Series::new_null(name.into(), 3)),
        Representative::Binary | Representative::Categorical | Representative::Enum => {
            Series::new(name.into(), [Some("1"), None, Some("3")])
                .cast(&polars_example_dtype(class))
                .ok()
        }
        _ => Series::new(name.into(), [Some(1_i64), None, Some(3)])
            .cast(&polars_example_dtype(class))
            .ok(),
    }
}

/// The structs `{x: n, y: s}` of each `n` of `values`, which is 1 or 3: `s` is `"a"` for 1 and
/// `"c"` for 3.
fn structs(values: &[i64]) -> Series {
    let strings: Vec<&str> = values
        .iter()
        .map(|value| if *value == 1 { "a" } else { "c" })
        .collect();
    let fields = [
        Series::new("x".into(), values),
        Series::new("y".into(), strings),
    ];
    StructChunked::from_series("".into(), values.len(), fields.iter())
        .expect("two columns of one height make a struct")
        .into_series()
}

/// The dtypes the tables have no class of, or have one class of for several units, zones and
/// categories: a `Datetime` and a `Duration` in every time unit, the `Datetime` with and without a
/// time zone, a decimal of the widest precision, and an `Enum` and a `Categorical` of categories
/// other than the measured ones. The walk reads each as the class that stands for it, or does not
/// judge it.
#[must_use]
pub fn dtypes_without_a_class() -> Vec<(String, DataType)> {
    let mut dtypes = Vec::new();
    for (unit, word) in [
        (TimeUnit::Nanoseconds, "ns"),
        (TimeUnit::Microseconds, "us"),
        (TimeUnit::Milliseconds, "ms"),
    ] {
        for zone in [None, Some(TimeZone::UTC)] {
            let dtype = DataType::Datetime(unit, zone.clone());
            if Representative::of(&from_polars_dtype(&dtype))
                .is_some_and(|class| polars_example_dtype(class) == dtype)
            {
                continue;
            }
            let label = zone.map_or_else(
                || format!("Datetime({word})"),
                |_| format!("Datetime({word}, UTC)"),
            );
            dtypes.push((label, dtype));
        }
        let duration = DataType::Duration(unit);
        if Representative::of(&from_polars_dtype(&duration))
            .is_none_or(|class| polars_example_dtype(class) != duration)
        {
            dtypes.push((format!("Duration({word})"), duration));
        }
    }
    dtypes.push(("Decimal(38, 10)".to_owned(), DataType::Decimal(38, 10)));
    // Categories that no class column shares.
    if let Ok(enumeration) = FrozenCategories::new(["3", "1"]) {
        dtypes.push((
            "Enum reversed".to_owned(),
            DataType::from_frozen_categories(enumeration),
        ));
    }
    dtypes.push((
        "Categorical named".to_owned(),
        DataType::from_categories(Categories::new(
            "n".into(),
            "".into(),
            CategoricalPhysical::U8,
        )),
    ));
    dtypes
}

/// The lists and the arrays of the naive and the time-zone-aware `Datetime`, the `Duration` and the
/// `Decimal` dtypes of every time unit, time zone and precision, which the classes of the tables
/// read as the one class of their inner dtype: a column of each is stored in the world, as a column
/// of a table is, where a call that gathers a list or an array makes it of what it is given.
#[must_use]
pub fn nested_units() -> Vec<(String, DataType)> {
    let mut inner = Vec::new();
    for (unit, word) in [
        (TimeUnit::Milliseconds, "ms"),
        (TimeUnit::Microseconds, "us"),
        (TimeUnit::Nanoseconds, "ns"),
    ] {
        inner.push((format!("Datetime({word})"), DataType::Datetime(unit, None)));
        inner.push((
            format!("Datetime({word}, UTC)"),
            DataType::Datetime(unit, Some(TimeZone::UTC)),
        ));
        inner.push((format!("Duration({word})"), DataType::Duration(unit)));
    }
    inner.push(("Decimal(10, 2)".to_owned(), DataType::Decimal(10, 2)));
    inner.push(("Decimal(38, 10)".to_owned(), DataType::Decimal(38, 10)));
    let mut dtypes = Vec::new();
    for (label, element) in inner {
        dtypes.push((
            format!("List({label})"),
            DataType::List(Box::new(element.clone())),
        ));
        dtypes.push((
            format!("Array({label}, 2)"),
            DataType::Array(Box::new(element), 2),
        ));
    }
    dtypes
}

/// A list or an array of integers cast to `dtype`: `[1, 3]`, a null and `[3]` (an array `[3, 1]`).
fn nested_values(dtype: &DataType, name: &str) -> Option<Series> {
    let is_array = matches!(dtype, DataType::Array(..));
    let rows: [Option<Vec<i64>>; 3] = [
        Some(vec![1, 3]),
        None,
        Some(if is_array { vec![3, 1] } else { vec![3] }),
    ];
    ListChunked::from_iter(rows.map(|row| row.map(|row| Series::new("".into(), row))))
        .into_series()
        .with_name(name.into())
        .cast(dtype)
        .ok()
}

/// The labels of [`arrays_of_nested_values`] whose inner dtype holds no dtype that Polars stores as
/// another dtype: no rule refuses a call of them for the dtype it would lose.
pub const KEPT_NESTED_ARRAYS: [&str; 4] = [
    "Array(List(Int64), 1)",
    "Array(List(Binary), 1)",
    "Array(Array(String, 2), 1)",
    "Array(Struct(x: Int64), 1)",
];

/// The arrays of one list, array or struct each, of which the tables have a class for the arrays
/// of structs alone: every dtype
/// that Polars stores as another dtype stands in one of them, behind a list, an array and a field,
/// and each way of nesting also holds a dtype that Polars stores as it is. A row holds one such
/// value, a null or another. No column of the world is one of them, so a grid that asks of them
/// adds them to its own table.
///
/// # Panics
///
/// Where Polars does not build one of them, which is a fault of the list.
#[must_use]
pub fn arrays_of_nested_values() -> Vec<(String, Series)> {
    let scalar = |inner: Inner| values_of(inner.class(), "x").expect("a column of the element");
    let list = |inner: Inner| {
        values_of(Representative::List(inner), "x").expect("a column of lists of the element")
    };
    let array = |inner: Inner| {
        values_of(Representative::Array(inner), "x").expect("a column of arrays of the element")
    };
    let structure = |inner: Inner| {
        StructChunked::from_series("x".into(), 3, [scalar(inner)].iter())
            .expect("a struct of one field")
            .into_series()
    };
    // The first row of `values`, a null and its third row, each as a list of one value.
    let one_of_each_row = |values: &Series| {
        ListChunked::from_iter([
            Some(values.slice((0_usize, 1))),
            None,
            Some(values.slice((2_usize, 1))),
        ])
        .into_series()
    };
    let map = |values: Series| {
        values
            .cast(&DataType::Map(
                Box::new(DataType::String),
                Box::new(DataType::Int64),
            ))
            .expect("a list of entries cast to a map")
    };
    let entries = StructChunked::from_series(
        "".into(),
        3,
        [
            Series::new("key".into(), ["a", "b", "c"]),
            Series::new("value".into(), [1_i64, 2, 3]),
        ]
        .iter(),
    )
    .expect("the entries of a map")
    .into_series();
    [
        ("Array(List(Date), 1)", list(Inner::Date)),
        ("Array(List(Categorical), 1)", list(Inner::Categorical)),
        ("Array(Array(Enum, 2), 1)", array(Inner::Enum)),
        ("Array(Array(Decimal(10, 2), 2), 1)", array(Inner::Decimal)),
        ("Array(Struct(x: Time), 1)", structure(Inner::Time)),
        (
            "Array(Struct(x: Categorical), 1)",
            structure(Inner::Categorical),
        ),
        (
            "Array(List(Struct(x: Duration(us))), 1)",
            one_of_each_row(&structure(Inner::Duration)),
        ),
        (
            "Array(Map(String, Int64), 1)",
            map(one_of_each_row(&entries)),
        ),
        ("Array(List(Int64), 1)", list(Inner::Int64)),
        ("Array(List(Binary), 1)", list(Inner::Binary)),
        ("Array(Array(String, 2), 1)", array(Inner::String)),
        ("Array(Struct(x: Int64), 1)", structure(Inner::Int64)),
    ]
    .into_iter()
    .map(|(label, held)| {
        let dtype = DataType::Array(Box::new(held.dtype().clone()), 1);
        let column = one_of_each_row(&held)
            .cast(&dtype)
            .expect("lists of one value cast to arrays of one")
            .with_name(name_of(label).into());
        (label.to_owned(), column)
    })
    .collect()
}

/// The columns besides those of the classes, which group, key and test: `k`, strings with a repeat;
/// `n`, integers with a repeat; `m`, integers all different; `f`, Booleans with a null.
const HELPERS: [&str; 4] = ["k", "n", "m", "f"];

fn helpers(prefix: &str) -> Vec<Series> {
    vec![
        Series::new(format!("{prefix}k").as_str().into(), ["a", "b", "a"]),
        Series::new(format!("{prefix}n").as_str().into(), [1_i64, 1, 2]),
        Series::new(format!("{prefix}m").as_str().into(), [3_i64, 4, 5]),
        Series::new(
            format!("{prefix}f").as_str().into(),
            [Some(true), Some(false), None],
        ),
    ]
}

/// The world: the tables and the columns of the axis.
pub struct World {
    frame: DataFrame,
    other: DataFrame,
    columns: Vec<Column>,
    left_out: Vec<LeftOut>,
}

static WORLD: LazyLock<World> = LazyLock::new(World::make);

impl World {
    /// The world, made once for the process.
    #[must_use]
    pub fn get() -> &'static Self {
        &WORLD
    }

    fn make() -> Self {
        let mut series: Vec<Series> = Vec::new();
        let mut columns: Vec<Column> = Vec::new();
        let mut left_out: Vec<LeftOut> = Vec::new();
        for class in Representative::ALL {
            let label = class.name().to_owned();
            let name = name_of(&label);
            match values_of(class, &name) {
                Some(values) if values.dtype() == &polars_example_dtype(class) => {
                    columns.push(Column {
                        label,
                        name,
                        dtype: values.dtype().clone(),
                        class: Some(class),
                    });
                    series.push(values);
                }
                Some(values) => left_out.push(LeftOut {
                    label,
                    reason: format!(
                        "its values made of integers are {}, not {}",
                        values.dtype(),
                        polars_example_dtype(class)
                    ),
                }),
                None => left_out.push(LeftOut {
                    label,
                    reason: "no column of it can be made of integers".to_owned(),
                }),
            }
        }
        for (label, dtype) in dtypes_without_a_class() {
            let name = name_of(&label);
            let base = if matches!(dtype, DataType::Enum(..) | DataType::Categorical(..)) {
                Series::new(name.as_str().into(), [Some("1"), None, Some("3")])
            } else {
                Series::new(name.as_str().into(), [Some(1_i64), None, Some(3)])
            };
            match base.cast(&dtype) {
                Ok(values) => {
                    columns.push(Column {
                        label,
                        name,
                        class: Representative::of(&from_polars_dtype(values.dtype())),
                        dtype: values.dtype().clone(),
                    });
                    series.push(values);
                }
                Err(error) => left_out.push(LeftOut {
                    label,
                    reason: format!("no column of it can be made: {error}"),
                }),
            }
        }
        for (label, dtype) in nested_units() {
            // The class columns hold one of them already.
            if columns.iter().any(|column| column.dtype == dtype) {
                continue;
            }
            let name = name_of(&label);
            match nested_values(&dtype, &name) {
                Some(values) if values.dtype() == &dtype => {
                    columns.push(Column {
                        label,
                        name,
                        class: Representative::of(&from_polars_dtype(values.dtype())),
                        dtype,
                    });
                    series.push(values);
                }
                _ => left_out.push(LeftOut {
                    label,
                    reason: "no column of it can be made of integers".to_owned(),
                }),
            }
        }
        let empty = ListChunked::from_iter([
            Some(Series::new("".into(), Vec::<i64>::new())),
            None,
            Some(Series::new("".into(), Vec::<i64>::new())),
        ])
        .into_series()
        .with_name("c_empty_lists".into());
        columns.push(Column {
            label: "empty lists".to_owned(),
            name: "c_empty_lists".to_owned(),
            class: Representative::of(&from_polars_dtype(empty.dtype())),
            dtype: empty.dtype().clone(),
        });
        series.push(empty);
        let others: Vec<Series> = series
            .iter()
            .map(|column| {
                column
                    .clone()
                    .with_name(format!("r{}", column.name()).as_str().into())
            })
            .chain(helpers("r"))
            .collect();
        series.extend(helpers(""));
        let frame = DataFrame::new(3, series.into_iter().map(FrameColumn::from).collect())
            .expect("columns of three rows");
        let other = DataFrame::new(3, others.into_iter().map(FrameColumn::from).collect())
            .expect("columns of three rows");
        Self {
            frame,
            other,
            columns,
            left_out,
        }
    }

    /// The table, with every column.
    #[must_use]
    pub const fn frame(&self) -> &DataFrame {
        &self.frame
    }

    /// The table a join takes, which holds every column of the world under the name
    /// [`Column::other_name`] gives it, and the helpers as `rk`, `rn`, `rm` and `rf`.
    #[must_use]
    pub const fn other(&self) -> &DataFrame {
        &self.other
    }

    /// The table of the helpers and the columns `labels`, each once, which a grid that asks of one
    /// column at a time runs on, so that Polars is not given what a cell does not read.
    ///
    /// # Panics
    ///
    /// When a label is no column of the world.
    #[must_use]
    pub fn of(&self, labels: &[&str]) -> DataFrame {
        let mut names: Vec<String> = Vec::new();
        for name in labels
            .iter()
            .map(|label| self.column(label).name.clone())
            .chain(HELPERS.iter().map(|name| (*name).to_owned()))
        {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        self.frame
            .select(names)
            .expect("the world holds every column it names")
    }

    /// The column labelled `label`.
    ///
    /// # Panics
    ///
    /// When there is none.
    #[must_use]
    pub fn column(&self, label: &str) -> &Column {
        self.columns
            .iter()
            .find(|column| column.label == label)
            .unwrap_or_else(|| panic!("the world has no column {label}"))
    }

    /// Every column, as an axis named `name`, with what no column could be made of left out.
    #[must_use]
    pub fn columns(&self, name: &'static str) -> Choices<Column> {
        let mut axis = Choices::new(name);
        for column in &self.columns {
            axis = axis.with(column.label.clone(), column.clone());
        }
        for left in &self.left_out {
            axis = axis.leave_out(left.label.clone(), left.reason.clone());
        }
        axis
    }

    /// Every column of [`columns`](Self::columns) at the run's [`Scale`]: a quick run keeps the
    /// first column of each [`Column::dtype_group`].
    #[must_use]
    pub fn columns_of_run(&self, name: &'static str) -> Choices<Column> {
        self.columns(name)
            .one_of_each(Scale::of_run(), DTYPE_GROUP_OF_COLUMN, |_, column| {
                column.dtype_group()
            })
    }

    /// A list of the values of `class` connected as an input, as the run builds it, named
    /// `list_of_` and the name of its column: `None` for a struct, which no list is connected of,
    /// or a class whose values cannot be made.
    #[must_use]
    pub fn list_of(&self, class: Representative) -> Option<(String, Series)> {
        if class == Representative::Struct {
            return None;
        }
        let values = values_of(class, "list")?;
        (values.dtype() == &polars_example_dtype(class))
            .then(|| (format!("list_of_{}", name_of(class.name())), values))
    }

    /// One column of each class, as an axis named `name`. The dtypes without a class of their own,
    /// the column of empty lists and the classes no column could be made of are left out.
    #[must_use]
    pub fn classes(&self, name: &'static str) -> Choices<Column> {
        self.columns(name)
            .keep_unless(|label, column| match column.class {
                Some(class)
                    if class.name() == label && polars_example_dtype(class) == column.dtype =>
                {
                    None
                }
                Some(class) => Some(format!(
                    "the tables read it as {class}, which has its own column"
                )),
                None => Some("the tables have no class of the dtype".to_owned()),
            })
    }
}
