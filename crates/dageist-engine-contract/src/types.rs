//! Runtime schema and dtype data used by the editor.

use std::{error::Error, fmt, slice};

use crate::categories::{Categories, EnumCategories};

/// The time unit of a `Datetime` or `Duration`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeUnit {
    /// A billion ticks per second.
    Nanoseconds,
    /// A million ticks per second.
    Microseconds,
    /// A thousand ticks per second.
    Milliseconds,
}

impl TimeUnit {
    /// The ASCII abbreviation used in authored units.
    #[must_use]
    pub const fn to_ascii(self) -> &'static str {
        match self {
            Self::Nanoseconds => "ns",
            Self::Microseconds => "us",
            Self::Milliseconds => "ms",
        }
    }

    /// The unit written with the ASCII abbreviation [`to_ascii`](Self::to_ascii) gives.
    #[must_use]
    pub fn from_ascii(word: &str) -> Option<Self> {
        match word {
            "ns" => Some(Self::Nanoseconds),
            "us" => Some(Self::Microseconds),
            "ms" => Some(Self::Milliseconds),
            _ => None,
        }
    }
}

impl fmt::Display for TimeUnit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Nanoseconds => "ns",
            Self::Microseconds => "μs",
            Self::Milliseconds => "ms",
        })
    }
}

/// The dtype of a field or value.
///
/// Its display spelling is the dtype spelling used by execution diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dtype {
    /// An eight-bit signed integer.
    Int8,
    /// A sixteen-bit signed integer.
    Int16,
    /// A thirty-two-bit signed integer.
    Int32,
    /// A sixty-four-bit signed integer.
    Int64,
    /// A one-hundred-and-twenty-eight-bit signed integer.
    Int128,
    /// An eight-bit unsigned integer.
    UInt8,
    /// A sixteen-bit unsigned integer.
    UInt16,
    /// A thirty-two-bit unsigned integer.
    UInt32,
    /// A sixty-four-bit unsigned integer.
    UInt64,
    /// A one-hundred-and-twenty-eight-bit unsigned integer.
    UInt128,
    /// A half-precision float.
    Float16,
    /// A single-precision float.
    Float32,
    /// A double-precision float.
    Float64,
    /// A UTF-8 string.
    String,
    /// A string of bytes.
    Binary,
    /// A string of one of the categories, which grow as values are read.
    Categorical(Categories),
    /// A string of one of the categories, which the dtype names.
    Enum(EnumCategories),
    /// A Boolean value.
    Boolean,
    /// A null with no more specific dtype.
    Null,
    /// A date.
    Date,
    /// A time.
    Time,
    /// A datetime with a tick unit and an optional time zone.
    Datetime(TimeUnit, Option<String>),
    /// A duration with a tick unit.
    Duration(TimeUnit),
    /// A decimal with a precision followed by a scale.
    Decimal(usize, usize),
    /// A variable-length list of the given inner dtype.
    List(Box<Dtype>),
    /// A fixed-width array of the given inner dtype.
    Array(Box<Dtype>, usize),
    /// A struct with fields in their declared order.
    Struct(Vec<Field>),
    /// An unclassified dtype with its spellings from the backend.
    Unclassified {
        /// The short dtype name used by the catalogue.
        name: String,
        /// The spelling used in execution diagnostics.
        display: String,
    },
}

impl fmt::Display for Dtype {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = match self {
            Self::Int8 => "i8",
            Self::Int16 => "i16",
            Self::Int32 => "i32",
            Self::Int64 => "i64",
            Self::Int128 => "i128",
            Self::UInt8 => "u8",
            Self::UInt16 => "u16",
            Self::UInt32 => "u32",
            Self::UInt64 => "u64",
            Self::UInt128 => "u128",
            Self::Float16 => "f16",
            Self::Float32 => "f32",
            Self::Float64 => "f64",
            Self::String => "str",
            Self::Binary => "binary",
            Self::Categorical(_) => "cat",
            Self::Enum(_) => "enum",
            Self::Boolean => "bool",
            Self::Null => "null",
            Self::Date => "date",
            Self::Time => "time",
            Self::Datetime(unit, None) => return write!(formatter, "datetime[{unit}]"),
            Self::Datetime(unit, Some(zone)) => {
                return write!(formatter, "datetime[{unit}, {zone}]");
            }
            Self::Duration(unit) => return write!(formatter, "duration[{unit}]"),
            Self::Decimal(precision, scale) => {
                return write!(formatter, "decimal[{precision},{scale}]");
            }
            Self::List(dtype) => return write!(formatter, "list[{dtype}]"),
            Self::Array(dtype, width) => {
                let mut leaf = dtype.as_ref();
                while let Self::Array(inner, _) = leaf {
                    leaf = inner;
                }
                if !matches!(dtype.as_ref(), Self::Array(..)) {
                    return write!(formatter, "array[{leaf}, {width}]");
                }
                write!(formatter, "array[{leaf}, ({width}")?;
                let mut inner = dtype.as_ref();
                while let Self::Array(dtype, width) = inner {
                    write!(formatter, ", {width}")?;
                    inner = dtype;
                }
                return formatter.write_str(")]");
            }
            Self::Struct(fields) => return write!(formatter, "struct[{}]", fields.len()),
            Self::Unclassified { display, .. } => display,
        };
        formatter.write_str(word)
    }
}

/// A named field and its runtime dtype.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    name: String,
    dtype: Dtype,
}

impl Field {
    /// Creates a field with its exact name.
    pub fn new(name: impl Into<String>, dtype: Dtype) -> Self {
        Self {
            name: name.into(),
            dtype,
        }
    }

    /// The field name as supplied.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The field's runtime dtype.
    #[must_use]
    pub const fn dtype(&self) -> &Dtype {
        &self.dtype
    }
}

/// A column name repeated in a schema, exactly as supplied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateColumn(String);

impl DuplicateColumn {
    /// The repeated column name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DuplicateColumn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "duplicate column name {:?}", self.name())
    }
}

impl Error for DuplicateColumn {}

/// An ordered set of columns with exact names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Schema {
    columns: Vec<Field>,
    // Column indices in name order, for exact binary search without copying names.
    by_name: Vec<usize>,
}

impl Schema {
    /// Creates a schema in the supplied column order.
    ///
    /// # Errors
    ///
    /// Returns the repeated name if two columns have exactly the same name.
    pub fn try_from_columns(columns: Vec<Field>) -> Result<Self, DuplicateColumn> {
        let mut by_name: Vec<_> = (0..columns.len()).collect();
        by_name.sort_unstable_by_key(|&index| columns[index].name());
        for pair in by_name.windows(2) {
            let name = columns[pair[0]].name();
            if name == columns[pair[1]].name() {
                return Err(DuplicateColumn(name.to_owned()));
            }
        }
        Ok(Self { columns, by_name })
    }

    /// Finds the `Field` of the column with exactly this name.
    #[must_use]
    pub fn column(&self, name: &str) -> Option<&Field> {
        let position = self
            .by_name
            .binary_search_by(|&index| self.columns[index].name().cmp(name))
            .ok()?;
        Some(&self.columns[self.by_name[position]])
    }

    /// Finds the dtype of the column with exactly this name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Dtype> {
        self.column(name).map(Field::dtype)
    }

    /// The `Field` of each column, in their supplied order.
    #[must_use]
    pub fn columns(&self) -> &[Field] {
        &self.columns
    }

    /// Iterates over the `Field` of each column, in their supplied order.
    pub fn iter(&self) -> slice::Iter<'_, Field> {
        self.columns.iter()
    }

    /// The number of columns.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.columns.len()
    }

    /// Whether the schema has no columns.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{Dtype, Field, Schema, TimeUnit};

    #[test]
    fn a_time_unit_is_read_from_the_abbreviation_it_is_written_as() {
        for unit in [
            TimeUnit::Nanoseconds,
            TimeUnit::Microseconds,
            TimeUnit::Milliseconds,
        ] {
            assert_eq!(TimeUnit::from_ascii(unit.to_ascii()), Some(unit));
        }
        for word in ["", "s", "μs", "NS", "us ", "microseconds"] {
            assert_eq!(TimeUnit::from_ascii(word), None, "{word:?}");
        }
    }

    #[test]
    fn schema_preserves_order_and_uses_exact_names() {
        let schema = Schema::try_from_columns(vec![
            Field::new("value", Dtype::Int64),
            Field::new("Value", Dtype::Float64),
            Field::new(" value ", Dtype::Boolean),
        ])
        .unwrap();

        assert_eq!(
            schema.iter().map(Field::name).collect::<Vec<_>>(),
            ["value", "Value", " value "]
        );
        assert_eq!(schema.column("Value"), Some(&schema.columns()[1]));
        assert_eq!(schema.get("value"), Some(&Dtype::Int64));
        assert_eq!(schema.get(" value "), Some(&Dtype::Boolean));
        assert_eq!(schema.get("VALUE"), None);
        assert_eq!(schema.len(), 3);
        assert!(!schema.is_empty());
    }

    #[test]
    fn schema_refuses_a_repeated_name_with_a_different_dtype() {
        let error = Schema::try_from_columns(vec![
            Field::new("value", Dtype::Int64),
            Field::new("other", Dtype::Boolean),
            Field::new("value", Dtype::String),
        ])
        .unwrap_err();

        assert_eq!(error.name(), "value");
    }

    #[test]
    fn unclassified_dtypes_keep_distinct_display_spellings() {
        let first = Dtype::Unclassified {
            name: "backend enum".to_owned(),
            display: "enum".to_owned(),
        };
        let second = Dtype::Unclassified {
            name: "backend enum".to_owned(),
            display: "enum[ordered]".to_owned(),
        };
        let schema = Schema::try_from_columns(vec![
            Field::new("first", first.clone()),
            Field::new("second", second.clone()),
        ])
        .unwrap();

        assert_ne!(first, second);
        assert_eq!(schema.get("first"), Some(&first));
        assert_eq!(schema.get("second"), Some(&second));
        assert_eq!(first.to_string(), "enum");
        assert_eq!(second.to_string(), "enum[ordered]");
    }

    #[test]
    fn dtype_display_uses_the_execution_spellings() {
        for (dtype, expected) in [
            (Dtype::Int8, "i8"),
            (Dtype::Int16, "i16"),
            (Dtype::Int32, "i32"),
            (Dtype::Int64, "i64"),
            (Dtype::Int128, "i128"),
            (Dtype::UInt8, "u8"),
            (Dtype::UInt16, "u16"),
            (Dtype::UInt32, "u32"),
            (Dtype::UInt64, "u64"),
            (Dtype::UInt128, "u128"),
            (Dtype::Float16, "f16"),
            (Dtype::Float32, "f32"),
            (Dtype::Float64, "f64"),
            (Dtype::Null, "null"),
            (Dtype::String, "str"),
            (Dtype::Boolean, "bool"),
            (Dtype::Date, "date"),
            (Dtype::Time, "time"),
            (Dtype::Datetime(TimeUnit::Nanoseconds, None), "datetime[ns]"),
            (
                Dtype::Datetime(TimeUnit::Microseconds, Some("Etc/GMT+3".to_owned())),
                "datetime[μs, Etc/GMT+3]",
            ),
            (Dtype::Duration(TimeUnit::Milliseconds), "duration[ms]"),
            (Dtype::Decimal(10, 2), "decimal[10,2]"),
        ] {
            assert_eq!(dtype.to_string(), expected);
        }
    }

    #[test]
    fn dtype_display_preserves_container_depth_and_array_shape() {
        let leaf = Dtype::List(Box::new(Dtype::Decimal(10, 2)));
        let array = Dtype::Array(Box::new(leaf), 4);
        assert_eq!(array.to_string(), "array[list[decimal[10,2]], 4]");
        let cube = Dtype::Array(Box::new(Dtype::Array(Box::new(array), 3)), 2);
        assert_eq!(cube.to_string(), "array[list[decimal[10,2]], (2, 3, 4)]");
        let fields = vec![Field::new("first", cube), Field::new("second", Dtype::Time)];
        let structs = Dtype::List(Box::new(Dtype::Struct(fields)));
        assert_eq!(structs.to_string(), "list[struct[2]]");
    }
}
