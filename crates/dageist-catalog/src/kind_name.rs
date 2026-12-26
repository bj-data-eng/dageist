//! The one name of each kind of argument, as every message that names one writes it.

/// A kind of argument a parameter takes, or a value a document holds, as a message names it.
///
/// Every message that names a kind reads its name here, so each kind has one name: the
/// catalogue's argument checks, the dtype of a list literal and the step editor's refusals of an
/// edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KindName {
    /// An expression.
    Expression,
    /// The names of columns.
    ColumnNames,
    /// The name of one column.
    ColumnName,
    /// The name of a field of a `Struct`.
    FieldName,
    /// An integer.
    Integer,
    /// A float.
    Float,
    /// An integer or a float, where an integer is the float it equals.
    IntegerOrFloat,
    /// A string.
    String,
    /// A Boolean.
    Boolean,
    /// A `Date`.
    Date,
    /// One string of a fixed set, such as `closed="left"`.
    Choice,
    /// A dtype.
    Dtype,
    /// A duration string, such as `"1d"`.
    DurationString,
    /// A regular expression.
    RegularExpression,
    /// A time zone.
    TimeZone,
    /// A table.
    Table,
    /// A path.
    Path,
    /// Python's `None`.
    PythonNone,
    /// A dict of keys and values.
    Dict,
    /// A list.
    List,
    /// A list of Booleans.
    ListOfBooleans,
    /// A list of integers.
    ListOfIntegers,
    /// A list of strings.
    ListOfStrings,
    /// A literal of its own dtype: an integer, a float, a string or a Boolean.
    Literal,
    /// A [`Self::Literal`], or a list literal of them.
    LiteralOrList,
    /// A dict of column names to dtypes, or one dtype for every column.
    ColumnDtypes,
}

impl KindName {
    /// Every kind, in the order above.
    pub const ALL: [Self; 26] = [
        Self::Expression,
        Self::ColumnNames,
        Self::ColumnName,
        Self::FieldName,
        Self::Integer,
        Self::Float,
        Self::IntegerOrFloat,
        Self::String,
        Self::Boolean,
        Self::Date,
        Self::Choice,
        Self::Dtype,
        Self::DurationString,
        Self::RegularExpression,
        Self::TimeZone,
        Self::Table,
        Self::Path,
        Self::PythonNone,
        Self::Dict,
        Self::List,
        Self::ListOfBooleans,
        Self::ListOfIntegers,
        Self::ListOfStrings,
        Self::Literal,
        Self::LiteralOrList,
        Self::ColumnDtypes,
    ];

    /// The kind's name as a message writes it, with its article where it takes one:
    /// `an integer`, `a string`, `column names`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Expression => "an expression",
            Self::ColumnNames => "column names",
            Self::ColumnName => "one column name",
            Self::FieldName => "a `Struct` field name",
            Self::Integer => "an integer",
            Self::Float => "a float",
            Self::IntegerOrFloat => "an integer or a float",
            Self::String => "a string",
            Self::Boolean => "a Boolean",
            Self::Date => "a `Date`",
            Self::Choice => "one of the parameter's options",
            Self::Dtype => "a dtype",
            Self::DurationString => "a duration string",
            Self::RegularExpression => "a regular expression",
            Self::TimeZone => "a time zone",
            Self::Table => "a table",
            Self::Path => "a path",
            Self::PythonNone => "`None`",
            Self::Dict => "a dict",
            Self::List => "a list",
            Self::ListOfBooleans => "a list of Booleans",
            Self::ListOfIntegers => "a list of integers",
            Self::ListOfStrings => "a list of strings",
            Self::Literal => "an integer, float, string or Boolean literal",
            Self::LiteralOrList => {
                "an integer, float, string or Boolean literal, or a list literal of them"
            }
            Self::ColumnDtypes => "a dict of column names to dtypes, or a dtype",
        }
    }
}

impl std::fmt::Display for KindName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::KindName;

    #[test]
    fn each_kind_has_a_name_no_other_kind_has() {
        let names: HashSet<&str> = KindName::ALL.iter().map(|kind| kind.name()).collect();
        assert_eq!(names.len(), KindName::ALL.len());
    }

    #[test]
    fn the_names_are_the_standard_terms() {
        assert_eq!(KindName::Integer.name(), "an integer");
        assert_eq!(KindName::Float.name(), "a float");
        assert_eq!(KindName::String.name(), "a string");
        assert_eq!(KindName::Boolean.name(), "a Boolean");
        assert_eq!(KindName::FieldName.name(), "a `Struct` field name");
        assert_eq!(KindName::DurationString.name(), "a duration string");
        assert_eq!(KindName::RegularExpression.name(), "a regular expression");
        assert_eq!(KindName::Dict.to_string(), "a dict");
    }

    #[test]
    fn a_column_name_a_list_of_one_kind_and_an_integer_or_a_float_have_their_own_names() {
        assert_eq!(KindName::ColumnName.name(), "one column name");
        assert_eq!(KindName::ListOfBooleans.name(), "a list of Booleans");
        assert_eq!(KindName::ListOfIntegers.name(), "a list of integers");
        assert_eq!(KindName::ListOfStrings.name(), "a list of strings");
        assert_eq!(KindName::IntegerOrFloat.name(), "an integer or a float");
        assert_eq!(KindName::ListOfStrings.to_string(), "a list of strings");
    }
}
