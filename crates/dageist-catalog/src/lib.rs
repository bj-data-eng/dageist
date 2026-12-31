//! The operation catalogue, its argument schemas, and measured eligibility rules.
//!
//! The catalogue is the set of Polars operations that the step editor can offer, held as data.
//! Each [`Entry`] is one item of the Python Polars API, such as `Expr.shift` or
//! `LazyFrame.filter`. Saved steps keep its [`EntryId`]. An entry records what it applies to and
//! the [`Family`] that it is swapped within. It also records its [`Parameter`]s, its
//! [`Laziness`] and its [`EntryKind`]. For an expression method it records the [`Dtypes`] that the
//! method accepts on the value it follows.
//!
//! The catalogue stores no result dtype. Polars works the result dtype out from a schema, and the
//! tables in [`allowed`] hold which combinations Polars allows.
//!
//! A parameter has Python's name and default, one [`Kind`] and one [`Shape`]. The set of kinds is
//! closed. The view draws each kind one way, so a new operation needs data and not a new drawing.
//! [`ParameterDefault`] keeps each default as Python writes it. [`DefaultValue`] holds the parsed
//! value, so that no other package parses Python.
//!
//! The functions [`validate_arguments`] and [`call::validate_named_arguments`] check the arguments
//! of an authored call against its parameters. They check the name, the shape, the kind and the
//! choice of each argument, and then whether a parameter is given twice. The editor checks each
//! call as it reads or edits a document. The Polars adapter checks each call again when it admits
//! a request, before it builds the call in Polars. An error keeps its location in the argument.
//!
//! [`left_out()`] lists each item of `api/polars/python.txt` that has no entry, with its
//! [`Reason`].
//!
//! [The catalogue model](../../../.agents/skills/dageist-catalogue/references/the-catalogue.md)
//! maps each other fact to its owner and lists the checks that hold the catalogue to Polars.

#![deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]

mod aggregations;
pub mod allowed;
mod arguments;
pub mod binning;
pub mod call;
pub mod choices;
mod comparison;
mod constant_body;
mod counting;
pub mod datetime;
mod decay;
mod defaults;
mod engine_compatibility;
mod entries;
pub mod fill;
mod group_values;
mod height;
pub mod interval;
mod joined;
mod kept_dtype;
mod kind_name;
mod left_out;
mod omitted;
mod parsing;
mod struct_body;
pub mod temporal_format;

#[cfg(test)]
mod tests;

pub use aggregations::AGGREGATIONS;
pub use arguments::{
    ArgumentError, ArgumentErrorKind, ArgumentPart, ArgumentValue, ArgumentView, validate_argument,
    validate_arguments,
};
pub use comparison::Comparison;
pub use constant_body::{
    is_given_a_constant_body, is_given_as_list, may_be_constant, refuses_a_constant_body,
};
pub use counting::Counting;
pub use decay::{Decay, alpha_of, python_repr};
pub use defaults::{DefaultValue, ParameterDefault};
pub use group_values::{Finish, GroupValues};
pub use height::{CallHeight, Height, call_height, planned_height, planned_height_of_the_start};
pub use joined::columns_of_both;
pub use kept_dtype::{CALLS_THAT_KEEP_A_DTYPE, keeps_its_dtype};
pub use kind_name::KindName;
pub use left_out::{LeftOut, Reason, left_out};
pub use omitted::{OmittedForm, omitted_forms};
pub use parsing::{TemporalParse, parses_strings_to_temporal};
pub use struct_body::{
    LITERAL_CALLS, ValuesHeld, gives_one_value_for_each_group, is_made_row_by_row,
    may_give_one_value, reads_a_field, reads_the_rows, stays_a_literal, stays_one_value,
    struct_items, values_held,
};

use dageist_engine_contract::Dtype;
use dageist_engine_contract::polars::DurationUse;

/// The identifier of an entry: the Python owner and name, such as
/// `Expr.shift`, `Expr.dt.offset_by`, `LazyFrame.filter` or `polars.col`.
/// Saved steps keep it, so it does not change when Polars renames an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(&'static str);

impl EntryId {
    /// The identifier as a string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// What an entry is applied to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applies {
    /// A method of an expression, such as `shift`. The methods of the namespaces of an expression
    /// are included, such as `dt.offset_by`.
    Expression,
    /// A method of a `LazyFrame`, or a function of tables such as `polars.concat`, which begins a
    /// step on a table. It gives a `LazyFrame`, or a `LazyGroupBy` as `group_by`, `rolling` and
    /// `group_by_dynamic` do. A [`Grouped`](Self::Grouped) call finishes the `LazyGroupBy`.
    Frame,
    /// A method of the `LazyGroupBy` that a call that groups gives, such as `group_by`. `having`
    /// filters the groups. `agg`, its shortcuts, `head` and `tail` finish the `LazyGroupBy`. The
    /// call comes after the call that groups, which begins its step.
    Grouped,
    /// A function that makes an expression from its arguments, such as `col`.
    Function,
    /// A call of a `when-then-otherwise` expression: `when`, `then` or `otherwise`. The call
    /// begins, continues or ends the condition. Of these calls, `otherwise` alone gives an
    /// expression.
    Condition,
    /// A reader entry, such as `polars.scan_parquet`, which a reader calls. A reader gives the
    /// table of the start of a query. The entry is no step and stands in no expression.
    Reader,
    /// A writer entry, such as `LazyFrame.sink_parquet`, which a writer calls. A writer is the end
    /// of a query: it writes the table of the last step to a file. The entry is no step and stands
    /// in no expression.
    Writer,
}

impl Applies {
    /// Whether the entry is a call of a step of the list, as against what stands in an
    /// expression: a method of a lazy frame or a function of tables, which begins a step, or a
    /// method of a lazy group by, which a step that groups continues and finishes with.
    #[must_use]
    pub const fn is_of_a_step(self) -> bool {
        matches!(self, Self::Frame | Self::Grouped)
    }

    /// Whether the entry stands in an expression: a method, a function or a call of a condition.
    /// A call of a step, a reader of a file and a writer of one stand in none.
    #[must_use]
    pub const fn stands_in_an_expression(self) -> bool {
        matches!(self, Self::Expression | Self::Function | Self::Condition)
    }

    /// Everything an entry applies to.
    pub const ALL: [Self; 7] = [
        Self::Expression,
        Self::Frame,
        Self::Grouped,
        Self::Function,
        Self::Condition,
        Self::Reader,
        Self::Writer,
    ];
}

/// A group of entries. The step editor can replace an entry with another member of the group, and
/// the rest of the step stays the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Family {
    /// Steps that change the table.
    Steps,
    /// Values from other rows, and comparisons with these values: `shift`, `first`, `last` and
    /// `diff`.
    Rows,
    /// The values in a different order, and their indices in that order: `sort`, `sort_by`,
    /// `reverse`, `arg_sort` and `rank`.
    Order,
    /// Cumulative values: `cum_sum`, `cum_count`, `cum_max`, `cum_min`, `cum_prod` and
    /// `cumulative_eval`.
    Cumulative,
    /// A statistic of the values in a rolling window along a column. For a method such as
    /// `rolling_sum` or `rolling_median`, the window is the last `window_size` values. For a method
    /// such as `rolling_mean_by` or `rolling_rank_by`, the window is the values in a duration of a
    /// key column. The family also holds the exponentially weighted statistics of the values before
    /// each row: `ewm_mean` and `ewm_mean_by`.
    Rolling,
    /// Arithmetic on values, such as `add`, `sub`, `mul`, `neg`, `abs`, `sign` and `clip`.
    Arithmetic,
    /// Roots, logarithms and the exponential, such as `sqrt`, `log` and `exp`. These methods give a
    /// float.
    Maths,
    /// Methods for angles, such as `sin`, `arccos`, `tanh` and `degrees`. These methods give a
    /// float.
    Trigonometry,
    /// Methods that round a numeric value: `round`, `ceil`, `floor`, `truncate` and
    /// `round_sig_figs`. Each method gives the dtype of its receiver.
    Rounding,
    /// Aggregations, which give one value per group, such as `sum`, `min`, `max`, `len`,
    /// `mean`, `median`, `std`, `quantile`, `arg_max`, `any` and `bitwise_and`.
    Aggregate,
    /// The methods of the `dt` namespace, for dates and times.
    Temporal,
    /// Methods that read, rename or unnest the fields of a `Struct`: `struct.field`,
    /// `rename_fields`, `drop`, `json_encode` and `unnest`.
    Structs,
    /// The methods of the `str` namespace that give a string. They change the case, strip
    /// characters from the ends, pad, reverse or replace the matches of a pattern.
    Strings,
    /// Methods that split or measure strings and binary values: `str.slice`, `str.head`,
    /// `str.split`, `str.join`, `bin.slice`, `bin.size` and the lengths. They give a part of a
    /// value, a list of parts, one string or a count.
    Substrings,
    /// Methods that search a string or a binary value with a pattern, such as `str.find`,
    /// `str.count_matches`, `str.extract` and `bin.find`. Each method takes what it searches for.
    /// They give the index of a match, the count of the matches or the matched substring.
    Search,
    /// Window functions within groups: `over`.
    Window,
    /// The calls after the call that groups. `having` filters the groups. `agg`, its shortcuts,
    /// `head` and `tail` finish the grouping.
    Grouped,
    /// Comparisons and tests that give a Boolean, such as `eq`, `gt`, `eq_missing`, `is_between`,
    /// `is_close`, `is_null`, `str.starts_with` and `str.contains`.
    Compare,
    /// Tests of what a value is, or of whether a value is repeated, such as `is_nan`,
    /// `is_infinite`, `is_unique` and `is_first_distinct`. These methods give a Boolean.
    Checks,
    /// Methods that combine or negate Booleans: `and`, `or`, `xor` and `not`. On integers, these
    /// methods are bitwise. The family also holds the counts of bits, such as
    /// `bitwise_count_ones`.
    Logic,
    /// Methods for nulls and NaNs, such as `fill_null`, `forward_fill`, `drop_nulls` and
    /// `null_count`.
    Nulls,
    /// Methods that change the dtype or the values, such as `cast`, `replace`, `str.strptime` and
    /// `to_physical`.
    Conversion,
    /// The name of the output of an expression: `alias`, and the methods of the `name` namespace.
    /// These methods keep the name, add to it, strip part of it, change its case or replace part
    /// of it.
    Names,
    /// The roots of an expression, such as `col` and `lit`.
    Functions,
    /// The calls of a `when-then-otherwise` expression: `when`, `then` and `otherwise`.
    Condition,
    /// The reader entries, whose calls give the table of the start of a query.
    Readers,
    /// The writer entries, whose calls write the table of the last step of a query to a file.
    Writers,
}

impl Family {
    /// Every family, in the order they are offered.
    pub const ALL: [Self; 27] = [
        Self::Steps,
        Self::Rows,
        Self::Order,
        Self::Cumulative,
        Self::Rolling,
        Self::Arithmetic,
        Self::Maths,
        Self::Trigonometry,
        Self::Rounding,
        Self::Aggregate,
        Self::Temporal,
        Self::Structs,
        Self::Strings,
        Self::Substrings,
        Self::Search,
        Self::Window,
        Self::Grouped,
        Self::Compare,
        Self::Checks,
        Self::Logic,
        Self::Nulls,
        Self::Conversion,
        Self::Names,
        Self::Functions,
        Self::Condition,
        Self::Readers,
        Self::Writers,
    ];

    /// The key the language files give the family's words under.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Steps => "steps",
            Self::Rows => "rows",
            Self::Order => "order",
            Self::Cumulative => "cumulative",
            Self::Rolling => "rolling",
            Self::Arithmetic => "arithmetic",
            Self::Maths => "maths",
            Self::Trigonometry => "trigonometry",
            Self::Rounding => "rounding",
            Self::Aggregate => "aggregate",
            Self::Temporal => "temporal",
            Self::Structs => "structs",
            Self::Strings => "strings",
            Self::Substrings => "substrings",
            Self::Search => "search",
            Self::Window => "window",
            Self::Grouped => "grouped",
            Self::Compare => "compare",
            Self::Checks => "checks",
            Self::Logic => "logic",
            Self::Nulls => "nulls",
            Self::Conversion => "conversion",
            Self::Names => "names",
            Self::Functions => "functions",
            Self::Condition => "condition",
            Self::Readers => "readers",
            Self::Writers => "writers",
        }
    }
}

/// A dtype group: the Polars dtypes that an entry takes for an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dtypes {
    /// Every dtype.
    Any,
    /// The integer and float dtypes.
    Numeric,
    /// The integer dtypes.
    Integer,
    /// `Datetime`, `Date`, `Time` and `Duration`.
    Temporal,
    /// `Datetime`.
    Datetime,
    /// `Date`.
    Date,
    /// `Time`.
    Time,
    /// `Duration`.
    Duration,
    /// `String`.
    String,
    /// `Binary`.
    Binary,
    /// `Categorical` and `Enum`.
    Categorical,
    /// `Boolean`.
    Boolean,
    /// `List`, of any inner dtype.
    List,
    /// `Array`, of any inner dtype and any width.
    Array,
    /// `Struct`, of any fields.
    Struct,
}

impl Dtypes {
    /// Every group, in the order they are listed.
    pub const ALL: [Self; 15] = [
        Self::Any,
        Self::Numeric,
        Self::Integer,
        Self::Temporal,
        Self::Datetime,
        Self::Date,
        Self::Time,
        Self::Duration,
        Self::String,
        Self::Binary,
        Self::Categorical,
        Self::Boolean,
        Self::List,
        Self::Array,
        Self::Struct,
    ];

    /// The key the language files give the group's words under.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Numeric => "numeric",
            Self::Integer => "integer",
            Self::Temporal => "temporal",
            Self::Datetime => "Datetime",
            Self::Date => "Date",
            Self::Time => "Time",
            Self::Duration => "Duration",
            Self::String => "String",
            Self::Binary => "Binary",
            Self::Categorical => "Categorical",
            Self::Boolean => "Boolean",
            Self::List => "List",
            Self::Array => "Array",
            Self::Struct => "Struct",
        }
    }
}

/// The dtype of a [`Kind::Value`] parameter, which holds a literal and not an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    /// An integer.
    Integer,
    /// A float.
    Float,
    /// A string.
    String,
    /// A `Date`.
    Date,
    /// A literal of the dtype it is written in: an integer, a float, a string or a Boolean. The
    /// `value` of `LazyFrame.fill_nan` is an example.
    Any,
    /// A literal as for [`ValueType::Any`], or a list literal of these literals, one level deep.
    /// The `value` of `lit` is an example: `lit` gives a list literal the dtype `List(T)`, as
    /// Python's `lit` does.
    AnyOrList,
}

impl ValueType {
    /// Every type of literal a parameter takes.
    pub const ALL: [Self; 6] = [
        Self::Integer,
        Self::Float,
        Self::String,
        Self::Date,
        Self::Any,
        Self::AnyOrList,
    ];
}

/// What a body is evaluated over. A body is an expression that a call evaluates over parts of a
/// value, in a scope of its own, in which `element()` stands for one part. A parameter whose
/// expression or expressions are bodies says so with [`Parameter::body`], whatever its shape is.
/// The readers of the fact, such as the walk and the text form, take one expression: a parameter
/// that is given several bodies needs them to read each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body {
    /// The values of each group, as the `aggregate_function` of `pivot` is. The call makes the
    /// groups, and the body reads no column of the table.
    GroupValues,
    /// The elements of each sub-list of the `List` that a method follows, as the `expr` of
    /// `list.eval` is. The body also reads the columns of the table, of which it reads the value of
    /// the row.
    ListElements,
    /// The elements of each sub-array of the `Array` that a method follows, as the `expr` of
    /// `arr.eval` is. The body reads the columns of the table as a body over the elements of a
    /// sub-list does.
    ArrayElements,
    /// The elements of each prefix of the values that a method follows, as the `expr` of
    /// `cumulative_eval` is: the values themselves, up to each of them. The body reads the columns
    /// of the table too, of which it reads the value of the last row of the prefix.
    PrefixElements,
    /// The fields of the `Struct` that a method follows, as each item of `struct.eval` and
    /// `struct.with_fields` is: `field()` reads one of them. Such a body is no scope of elements,
    /// and it stands in the context of the call, with the scopes of elements around it.
    StructFields,
}

impl Body {
    /// Whether the body is evaluated over elements of the value that a method follows, those of
    /// each sub-list, sub-array or prefix.
    #[must_use]
    pub const fn is_over_elements(self) -> bool {
        matches!(
            self,
            Self::ListElements | Self::ArrayElements | Self::PrefixElements
        )
    }
}

/// What a call makes of what the body over the elements of each sub-list, sub-array or prefix
/// gives: see [`Parameter::body_gives`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyGives {
    /// A `List` of its values, as `list.eval` does.
    Listed,
    /// The value of a body that is a scalar, and otherwise a `List` of its values, as `list.agg`
    /// and `arr.agg` do. Such a body must not be constant: see [`may_be_constant`].
    Aggregated,
    /// An `Array` of its values as wide as the value the call follows, or a `List` of them where
    /// the call's `as_list` is `True`, as `arr.eval` does. Without `as_list`, Polars takes only a
    /// body whose [planned height](planned_height) is that of a column. With it, the body must not
    /// be constant: see [`may_be_constant`].
    Arrayed,
    /// The elements for which the body, a predicate, is true, as `list.filter` does.
    Filtered,
    /// The value of a body that is a scalar for each prefix, as `cumulative_eval` does. Polars
    /// refuses another body. With `min_samples=0` it must not be constant: see
    /// [`may_be_constant`].
    ValuePerPrefix,
}

/// What a parameter holds. The set of kinds is closed. Each kind but `Held`, which is not drawn,
/// has one drawing and one way to edit it. A parameter that fits no kind is a design question. It
/// is not a reason for a new kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An expression: a column, a value or a connected input, and then methods. A numeric or
    /// string literal is a scalar expression. The dtype of the expression is in one of the
    /// listed dtype groups.
    Expression(&'static [Dtypes]),
    /// The names of input columns.
    Column,
    /// The name of a field of the `Struct` that the method follows. The engine knows the fields
    /// where the walk knows them. It refuses a name that is not a field of the `Struct` before it
    /// asks Polars.
    Field,
    /// A literal of the given type. It cannot be an expression. A parameter for which
    /// [`Parameter::takes_none`] is true can also hold Python's `None`, which differs from the
    /// parameter left out.
    Value(ValueType),
    /// A Boolean. If its default is `None`, the Boolean can also be unset, which leaves the choice
    /// to Polars.
    Boolean,
    /// One word of a closed set, as Polars writes it.
    Choice(&'static [&'static str]),
    /// A Polars dtype.
    Dtype,
    /// A Polars duration string, such as `1mo` or `-2d`.
    Duration,
    /// A regular expression, as Polars reads one: the syntax of Rust's `regex` crate, with the
    /// settings that Polars compiles it with. It is a string literal. A step document can hold a
    /// string that is not a valid pattern. When the step is built, the engine refuses the step at
    /// the parameter, with the reason. For a parameter with a Boolean option that makes the pattern
    /// a literal string, as `literal` does, see [`Parameter::literal_parameter`].
    Pattern,
    /// A time zone, as Polars reads one: a name from the time zone database, such as
    /// `Europe/Berlin`, or a fixed offset. It is a string literal. A step document can hold a
    /// string that is not a valid time zone. When the step is built, the engine refuses the step
    /// at the parameter, with Polars' reason. A parameter for which
    /// [`Parameter::takes_no_time_zone`] is true can also hold Python's `None`, which is no time
    /// zone.
    TimeZone,
    /// A table from the graph.
    Table,
    /// A file, folder or cloud location.
    Path,
    /// Pairs of a key and a value. Each side has its own kind.
    Pairs(&'static Kind, &'static Kind),
    /// The dtypes of columns: pairs of a column and a dtype, or one dtype for every column, as
    /// Python's `cast` takes its one parameter. Both forms belong to the one parameter. A `Pairs`
    /// kind does not hold the second form. A Boolean does not select between the forms. The
    /// argument is a dtype or pairs, and nothing else.
    ColumnDtypes,
    /// A parameter of Python's signature that stays at its default: it is not offered, and each
    /// argument for it is refused with the reason.
    Held(Held),
}

/// Why a parameter of Python's signature stays at its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The catalogue does not offer it yet.
    NotYetOffered,
    /// It takes a Python object, which a step document cannot hold.
    PythonObject,
    /// It takes credentials for cloud storage, of a reader.
    Credential,
    /// It takes credentials for cloud storage, of a writer.
    WriteCredential,
    /// The run chooses it: it changes how a file is read and not what is read.
    RunChoice,
    /// The run chooses it: it changes how a file is written and not what is written.
    WriteChoice,
    /// It is for a scan of a folder, a pattern or several files.
    SeveralFiles,
    /// It puts an absolute path of the machine in a column.
    MachinePath,
    /// Python keeps it private: its name begins with `_`.
    Private,
}

impl Held {
    /// The reason, as a fragment that a refusal of an argument ends with.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NotYetOffered => "dageist does not offer it yet",
            Self::PythonObject => "it takes a Python object, which a step document cannot hold",
            Self::Credential => "it connects to cloud storage, and a reader reads a local file",
            Self::WriteCredential => {
                "it connects to cloud storage, and a writer writes a local file"
            }
            Self::RunChoice => "the engine chooses how it reads the file",
            Self::WriteChoice => "the run chooses how it writes the file",
            Self::SeveralFiles => "a reader reads one file, by its path",
            Self::MachinePath => "it puts an absolute path of this machine in a column",
            Self::Private => "Python keeps it private",
        }
    }
}

/// What a list literal that an expression parameter also takes holds, which Python makes a
/// `Series` of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListItems {
    /// Integers.
    Integers,
    /// Integers, floats and nulls.
    Numeric,
}

/// A form of an argument that Python takes and the catalogue does not offer yet. The catalogue
/// refuses an argument of the form, and its refusal says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaterForm {
    /// A list of dtypes, as `schema_overrides` takes them in the order of the columns.
    ListOfDtypes,
    /// A dict of a column's name and a string, as `null_values` takes one for each column.
    DictOfStrings,
    /// A string such as `"full"`, or a dict of each statistic, as `statistics` takes them.
    StatisticsByName,
}

impl LaterForm {
    /// What an argument of the form is, as a refusal ends with it.
    #[must_use]
    pub const fn refused_as(self) -> &'static str {
        match self {
            Self::ListOfDtypes => "a list, which dageist does not offer yet",
            Self::DictOfStrings => "a dict, which dageist does not offer yet",
            Self::StatisticsByName => "a string or a dict, which dageist does not offer yet",
        }
    }
}

/// A dtype, or a group of dtypes, into which a reader parses no text of its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadDtype {
    /// `Null`.
    Null,
    /// `Duration`, of any time unit.
    Duration,
    /// `List`, of any inner dtype.
    List,
    /// `Binary`.
    Binary,
    /// `Time`, or a `List` that holds it at any depth.
    TimeAtAnyDepth,
    /// `Duration`, of any time unit, or a `List` that holds it at any depth.
    DurationAtAnyDepth,
}

impl UnreadDtype {
    /// Whether `dtype` is this one, or one of this group.
    #[must_use]
    pub const fn holds(self, dtype: &Dtype) -> bool {
        match (self, dtype) {
            (Self::Null, Dtype::Null)
            | (Self::Duration | Self::DurationAtAnyDepth, Dtype::Duration(_))
            | (Self::List, Dtype::List(_))
            | (Self::Binary, Dtype::Binary)
            | (Self::TimeAtAnyDepth, Dtype::Time) => true,
            (Self::TimeAtAnyDepth | Self::DurationAtAnyDepth, Dtype::List(inner)) => {
                self.holds(inner)
            }
            _ => false,
        }
    }
}

/// What a reader refuses of its `infer_schema_length`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LengthLimit {
    /// An integer past [`call::INFER_SCHEMA_LENGTH_BOUND`] where Polars reads it, since Polars
    /// reserves memory for that many rows before it reads one. A negative integer is refused by
    /// the rule of the counts of rows.
    Reserved,
    /// An integer below 1, which Python refuses.
    Positive,
}

/// How many of its kind a parameter holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// One.
    One,
    /// An ordered list.
    Many,
    /// One, or one for each item of the named parameter of the same entry.
    PerItem(&'static str),
}

/// The role an expression parameter plays beside the receiver, where Polars treats a numeric
/// literal without an explicit dtype differently for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Nothing sets it apart: a key to group by, a duration to offset by.
    Plain,
    /// The other side of an operation with the value the method follows, as
    /// arithmetic and comparisons combine two values. A numeric literal without an
    /// explicit dtype adapts to the other side, whichever side it is.
    Operand,
    /// What stands in for the values the method leaves missing, as the value
    /// `shift` fills with. A numeric literal without an explicit dtype adapts to the value the
    /// method follows, but the value the method follows does not adapt to it.
    Filler,
    /// A count or an index of rows, as `shift`'s `n` is. An integer literal there keeps
    /// its own dtype and adapts to no other.
    Count,
    /// The length a string is padded to, as `str.pad_start`'s `length` is: a count as
    /// [`Role::Count`] is, which Polars casts to an unsigned integer, so a negative integer literal
    /// without an explicit dtype is refused at schema resolution, where a count of rows or of
    /// characters from an end may be negative.
    Length,
    /// The power a value is raised to, as `pow`'s `exponent` is. A numeric literal
    /// without an explicit dtype adapts to the value the method follows, but that value
    /// does not adapt to it: a value raised to a power keeps its dtype.
    Exponent,
    /// What a value is divided by, as `truediv`'s `other` is. A numeric literal
    /// without an explicit dtype adapts to the value the method follows, and an integer value
    /// that the method follows adapts to it, but a float that the method follows does not: it is
    /// a `Float64` divided by any float.
    Divisor,
    /// What a value is divided by where the quotient is rounded to an integer, down by
    /// `floordiv` and toward zero by `truncdiv`, whose `other` are both so. A numeric literal
    /// without an explicit dtype adapts as an operand's does, except that a float literal beside a
    /// Boolean is a Boolean, which Polars cannot divide so, though it divides a
    /// Boolean by a float literal with an explicit dtype.
    RoundedDivisor,
    /// The base of a logarithm, as `log`'s `base` is. A numeric literal without an explicit dtype
    /// adapts to the value the method follows, where that is a float, as an operand's does, but the
    /// value the method follows does not adapt to it. A float literal beside a value that is no
    /// float, an integer, a `Boolean` or a `Decimal`, leaves the result the unresolved float the
    /// literal is, which a select resolves to a `Float64` where it ends and a sort key or a join's
    /// key does not.
    Base,
    /// A fraction from 0 to 1 that a method takes, as `quantile`'s `quantile` and `sample`'s
    /// `fraction` are. A numeric literal without an explicit dtype keeps its own dtype, whatever
    /// the value the method follows is, and adapts to no other: an `Int32` where it is an integer
    /// and a `Float64` where it is a float. Polars reads the value and not its dtype, so the call
    /// gives the same whichever it is.
    Share,
    /// A limit a value is held to, as `clip`'s bounds are. A numeric literal without an explicit
    /// dtype is cast to the dtype of the value the method follows, as strictly as Polars can: it
    /// refuses a value that dtype cannot hold, where an operand's would widen the dtype, and
    /// truncates a float to an integer beside integers. The value the method follows does not adapt
    /// to it, and keeps the dtype it has.
    Bound,
    /// What a method counts among the elements of each sub-list or sub-array it follows, as
    /// `list.count_matches`'s `element` is. It is compared with the elements, so a numeric literal
    /// without an explicit dtype adapts to the inner dtype and not to that of the list, which is
    /// not numeric; the value the method follows does not adapt to it.
    Element,
    /// What a method looks for among the elements of each sub-list or sub-array it follows, as
    /// `list.contains`'s `item` is. Polars takes it as the value it is, and does not adapt a
    /// numeric literal without an explicit dtype to the inner dtype: an integer is an `Int32`
    /// there, which is refused beside an inner dtype of floats, dates or strings, and a float is a
    /// `Float64`.
    Member,
    /// The other list of a call that sets two lists beside each other, as `set_union`'s other is:
    /// the elements of the list the method follows and the elements of this one are operands of one
    /// operation. A list literal is a list of its own dtype, whose elements are operands beside the
    /// receiver's elements, where a numeric literal is no list and adapts to no dtype.
    Peer,
}

impl Role {
    /// Whether the parameter counts rows or characters, for which an integer literal without an
    /// explicit dtype keeps its own dtype and adapts to no other.
    #[must_use]
    pub const fn is_a_count(self) -> bool {
        matches!(self, Self::Count | Self::Length)
    }
}

/// How a parameter that Polars takes as a scalar must be given it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarForm {
    /// A scalar that Polars can tell is one before execution: a numeric literal or an
    /// aggregation, and neither the rows, nor a count of values, nor the scalar that a method
    /// took of a scalar, as the first of them is.
    Scalar,
}

/// What a parameter that gives a number of values is given as many of as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsManyAs {
    /// The values of the value the method follows, or a scalar, which Polars broadcasts to each.
    TheReceiver,
    /// Exactly the values of the value the method follows, and as many as they: one value is not
    /// broadcast to many, nor many to one, as a rolling window's key is not.
    ExactlyTheReceiver,
    /// The values of the named parameter of the same entry.
    Parameter(&'static str),
}

/// Whether the expressions a parameter holds write columns of the table the
/// step gives. A column an expression writes is replaced, when the table the
/// step was given had it, even when the expression gives it the dtype it had;
/// an expression that is a bare column reference passes the column on and
/// writes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writes {
    /// What the parameter holds is read, not written: a key, a condition, a
    /// table.
    NoColumns,
    /// Each expression the parameter holds, and each entry of pairs of a
    /// column's name and an expression, writes the columns it names.
    Columns,
}

/// What a starred parameter of Python's signature takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variadic {
    /// `*name`: any number of arguments by position.
    Args,
    /// `**name`: any number of arguments by name, which the entry holds as
    /// pairs of a name and a value.
    Kwargs,
}

/// The part a parameter of the call that begins a step that groups plays in its grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grouper {
    /// Its expressions are keys of the grouping, those of pairs each named for its name.
    Key,
    /// The column it names is the index that the grouping makes its windows over.
    Index,
}

/// One parameter of an entry, named as Python names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameter {
    name: &'static str,
    kind: Kind,
    shape: Shape,
    default: ParameterDefault,
    role: Role,
    writes: Writes,
    keyword_only: bool,
    variadic: Option<Variadic>,
    at_least_one: bool,
    in_place_of: Option<&'static str>,
    shares_a_dtype_with: Option<&'static str>,
    as_many_as: Option<AsManyAs>,
    casts: &'static [&'static str],
    non_strict_beside: Option<&'static str>,
    adapts_to_numeric_only: bool,
    broadcasts: bool,
    literal_parameter: Option<&'static str>,
    columns_of: Option<&'static str>,
    names_the_fields_of_the_result: bool,
    offered: bool,
    duration_string: Option<DurationUse>,
    takes_no_time_zone: bool,
    takes_none: bool,
    takes_a_list_alone: bool,
    later_form: Option<LaterForm>,
    unread_dtypes: &'static [UnreadDtype],
    length_limit: Option<LengthLimit>,
    list_items: Option<ListItems>,
    json_path: bool,
    broadcasts_in_a_window: bool,
    scalar_form: Option<ScalarForm>,
    decay: Option<Decay>,
    grouper: Option<Grouper>,
    body: Option<Body>,
    body_gives: BodyGives,
}

impl Parameter {
    const fn new(name: &'static str, kind: Kind, shape: Shape, default: ParameterDefault) -> Self {
        Self {
            name,
            kind,
            shape,
            default,
            role: Role::Plain,
            writes: Writes::NoColumns,
            keyword_only: false,
            variadic: None,
            at_least_one: false,
            in_place_of: None,
            shares_a_dtype_with: None,
            as_many_as: None,
            casts: &[],
            non_strict_beside: None,
            adapts_to_numeric_only: false,
            broadcasts: true,
            literal_parameter: None,
            columns_of: None,
            names_the_fields_of_the_result: false,
            offered: true,
            duration_string: None,
            takes_no_time_zone: false,
            takes_none: false,
            takes_a_list_alone: false,
            later_form: None,
            unread_dtypes: &[],
            length_limit: None,
            list_items: None,
            json_path: false,
            broadcasts_in_a_window: true,
            scalar_form: None,
            decay: None,
            grouper: None,
            body: None,
            body_gives: BodyGives::Listed,
        }
    }

    /// The same parameter, whose expression or expressions are each a body over `body`.
    const fn evaluated_over(mut self, body: Body) -> Self {
        assert!(
            matches!(self.kind, Kind::Expression(_))
                || matches!(body, Body::StructFields)
                    && matches!(self.kind, Kind::Pairs(_, Kind::Expression(_))),
            "only an expression is a body, and an item of a struct body its name too: no other \
             reader takes a name with a body"
        );
        self.body = Some(body);
        self
    }

    /// The same parameter, of a body over the elements of each sub-list, sub-array or prefix, of
    /// which the call makes `gives`.
    const fn giving(mut self, gives: BodyGives) -> Self {
        assert!(
            matches!(self.body, Some(body) if body.is_over_elements()),
            "only a body over the elements of a sub-list, a sub-array or a prefix says what its \
             call makes of it"
        );
        self.body_gives = gives;
        self
    }

    /// The same parameter, of which a step always gives at least one, though Python takes none:
    /// `and_` and `or_` are the expression they follow without an operand, and `clip` is it
    /// without a bound, which is no use to a step, so they are judged with one. The parameter is
    /// a starred one, or one of several that stand for one another, as `clip`'s two bounds do,
    /// or a Boolean that another parameter stands for, as `reinterpret`'s `signed` is the one a
    /// step always gives and its `dtype` is given in its place.
    const fn with_at_least_one(mut self) -> Self {
        assert!(
            matches!(self.default, ParameterDefault::Python(_))
                && matches!(self.kind, Kind::Expression(_) | Kind::Boolean),
            "only an optional parameter that holds expressions or a Boolean is one of which a step gives at least one"
        );
        self.at_least_one = true;
        self
    }

    /// The same parameter, of a dtype that the values of the expression parameters `named` are
    /// cast to, as `cast` casts what it follows: `replace_strict`'s `return_dtype` is
    /// what its `new` and its `default` are cast to. What Polars accepts of the cast
    /// is what it accepts of a `cast`, which the tables measure for `cast` and not again for each
    /// method that casts.
    const fn casting(mut self, named: &'static [&'static str]) -> Self {
        self.casts = named;
        self
    }

    /// The same parameter, whose cast is strict only where the expression parameter `other`
    /// is not given: given it, Polars casts the values as a non-strict `cast` that gives a null
    /// where a value does not cast, as `replace_strict` casts its `new` and its `default` to
    /// `return_dtype`.
    const fn casting_non_strict_beside(mut self, other: &'static str) -> Self {
        self.non_strict_beside = Some(other);
        self
    }

    /// The same parameter, which gives as many values as `as_many_as` or one: Polars refuses a
    /// replacement whose `new` has other numbers of values than its `old` and is not a scalar,
    /// and a strict one whose `default` has other numbers than the value it follows.
    const fn given_as_many_as(mut self, as_many_as: AsManyAs) -> Self {
        self.as_many_as = Some(as_many_as);
        self
    }

    /// The same parameter, which gives exactly as many values as the value the method follows:
    /// Polars refuses one value beside many values, and many beside one, of the key of a rolling
    /// window, of `ewm_mean_by`, of `ewm_sum_by` and of `interpolate_by`.
    const fn given_exactly_as_many_as_the_receiver(mut self) -> Self {
        self.as_many_as = Some(AsManyAs::ExactlyTheReceiver);
        self
    }

    /// The same parameter, whose value Polars casts, with that of the expression parameter
    /// `other`, to the supertype of both dtypes, as it does `replace_strict`'s `default` and `new`,
    /// and `is_between`'s upper bound, lower bound and receiver. Polars refuses two dtypes that
    /// have no supertype, and the tables, which judge each parameter apart, cannot say which pairs
    /// those are, so a call whose two dtypes differ is not judged.
    const fn sharing_a_dtype_with(mut self, other: &'static str) -> Self {
        self.shares_a_dtype_with = Some(other);
        self
    }

    /// The same parameter, which Python takes in place of the optional parameter `other`: one
    /// of the two is given and not both, as `fill_null`'s `strategy` is given in place of its
    /// `value`, `reinterpret`'s `dtype` in place of its `signed` and `sample`'s `fraction` in
    /// place of its `n`, an expression for an expression. A step that gives it does
    /// not give `other`, so what the tables measured of the method with `other` does not judge
    /// it.
    const fn given_in_place_of(mut self, other: &'static str) -> Self {
        self.in_place_of = Some(other);
        self
    }

    /// The same parameter, to which Polars gives a numeric literal without an explicit dtype the
    /// dtype of the numeric value it follows and no other: beside a `Date` or a `Duration` Polars
    /// refuses it as ambiguous, where it takes a numeric literal of a dtype, so the tables, which
    /// measured numeric columns of a dtype, say nothing of what the method gives with it.
    const fn adapting_to_numeric_only(mut self) -> Self {
        self.adapts_to_numeric_only = true;
        self
    }

    /// The same parameter, of which Polars does not broadcast a scalar receiver to many values:
    /// it takes a scalar only, as `shift`'s `n` and `fill_value`, which Polars refuses many values
    /// of, or the values it takes are listed and held by a rule of their own, as the values of a
    /// replacement are. A scalar receiver is broadcast to every other expression parameter of a
    /// method, so a method of a scalar given an operand of many values gives many.
    const fn not_broadcasting(mut self) -> Self {
        self.broadcasts = false;
        self
    }

    /// The same parameter, a pattern that Polars takes as a literal string where the Boolean option
    /// `literal_parameter` of the same entry is true, as `literal` makes it: the string is then no
    /// regular expression, whatever it holds. An expression parameter that has one, as the
    /// separator of a split has, is a pattern where it is a string literal and the option is
    /// not true.
    const fn with_literal_parameter(mut self, literal_parameter: &'static str) -> Self {
        assert!(
            matches!(self.kind, Kind::Pattern | Kind::Expression(_)),
            "only a pattern, or an expression that may hold one, is a literal string by a Boolean"
        );
        self.literal_parameter = Some(literal_parameter);
        self
    }

    /// The same parameter, whose columns are those of the table given for the parameter `table` of
    /// the same entry, and not those of the table the step begins with, as `right_on` names
    /// columns of `other`.
    const fn reading_columns_of(mut self, table: &'static str) -> Self {
        assert!(
            matches!(self.kind, Kind::Expression(_) | Kind::Column),
            "only an expression or a column reads the columns of a table"
        );
        self.columns_of = Some(table);
        self
    }

    /// The same parameter, which names the index column that the grouping of its step makes its
    /// windows over.
    const fn indexing_windows(mut self) -> Self {
        assert!(
            matches!(self.kind, Kind::Column),
            "the index of a window grouping is a column"
        );
        self.grouper = Some(Grouper::Index);
        self
    }

    /// The same parameter, whose expressions are keys of the grouping of its step.
    const fn grouping_by_key(mut self) -> Self {
        assert!(
            matches!(self.kind, Kind::Expression(_) | Kind::Pairs(..)),
            "only an expression, or a name and an expression, is a key"
        );
        self.grouper = Some(Grouper::Key);
        self
    }

    /// The same parameter, which the editor does not offer: it is in Python's signature and so in
    /// the catalogue, but setting it changes nothing here, as `strict` of a method that takes a
    /// pattern as a literal, which is refused when it is no pattern whatever `strict` says.
    const fn not_offered(mut self) -> Self {
        self.offered = false;
        self
    }

    /// The same parameter, an expression that holds a duration string where it is a string
    /// literal, as `truncate`'s `every` and `offset_by`'s `by` do, or a duration, as a rolling
    /// window's length is: Polars parses it as one at execution, and the editor refuses the string
    /// it does not parse at the parameter, with Polars' words, where it is built.
    const fn holding_a_duration_string(mut self, using: DurationUse) -> Self {
        assert!(
            matches!(self.kind, Kind::Expression(_) | Kind::Duration),
            "only an expression or a duration may hold a duration string literal"
        );
        self.duration_string = Some(using);
        self
    }

    /// The same parameter, of which Polars broadcasts a scalar receiver to many values
    /// where the expression is selected, as it does every other, but not where a window follows: a
    /// window maps what it is given to as many values as it has, and the scalar a component
    /// widens is refused with the length of its output. `dt.replace`'s components are so.
    const fn not_broadcasting_in_a_window(mut self) -> Self {
        self.broadcasts_in_a_window = false;
        self
    }

    /// The same parameter, a string literal that is a JSON path, as `json_path_match`'s is: Polars
    /// compiles it before it reads a row, so the editor asks the engine whether it compiles the
    /// path and refuses one it does not at the parameter, with Polars' words. The string stays a
    /// string, which is why this marks the parameter and does not make it a kind of its own, as a
    /// pattern is.
    const fn holding_a_json_path(mut self) -> Self {
        assert!(
            matches!(self.kind, Kind::Value(ValueType::String)),
            "only a string may hold a JSON path"
        );
        self.json_path = true;
        self
    }

    /// The same parameter, a time zone that may also be `None`, which takes the time zone off a
    /// `Datetime`, as Python's `replace_time_zone` is given `None`.
    const fn or_no_time_zone(mut self) -> Self {
        assert!(
            matches!(self.kind, Kind::TimeZone),
            "only a time zone may be none"
        );
        self.takes_no_time_zone = true;
        self
    }

    /// The same parameter, an expression that may also be a list literal of integers, as
    /// Python's `gather` takes its `indices`: Python makes the list a `Series` of `Int64` and
    /// selects it from the table, as it does any other expression. The list is the
    /// parameter's own value and no expression, which is why this marks the parameter and does not
    /// make a kind of its own.
    const fn or_list_of_integers(mut self) -> Self {
        assert!(
            matches!(self.kind, Kind::Expression(_)) && matches!(self.shape, Shape::One),
            "only an expression given once may be a list of integers"
        );
        self.list_items = Some(ListItems::Integers);
        self
    }

    /// The same parameter, an expression that may also be a list literal of integers, floats and
    /// nulls, as `hist` takes its `bins`: Python makes the list a `Series` of the dtype of its
    /// first element that is no null. As for a list of integers, the list is the parameter's own
    /// value and no expression.
    const fn or_numeric_list(mut self) -> Self {
        assert!(
            matches!(self.kind, Kind::Expression(_)) && matches!(self.shape, Shape::One),
            "only an expression given once may be a list of integers or floats"
        );
        self.list_items = Some(ListItems::Numeric);
        self
    }

    /// The same parameter, a pattern whose groups name the fields of the struct the method gives,
    /// so that what the method gives is not known until the pattern is.
    const fn naming_the_fields_of_the_result(mut self) -> Self {
        assert!(
            matches!(self.kind, Kind::Pattern),
            "only a pattern names the fields of a result"
        );
        self.names_the_fields_of_the_result = true;
        self
    }

    /// The same parameter, which Python writes with the stars that make it
    /// take any number of arguments.
    const fn with_variadic(mut self, variadic: Variadic) -> Self {
        self.variadic = Some(variadic);
        self
    }

    /// The same parameter, one of the four ways of telling an exponentially weighted method how
    /// fast its weights fall, of which Python takes exactly one and checks the range of: the
    /// catalogue states it once, as [`Decay`].
    const fn decaying(mut self, way: Decay) -> Self {
        assert!(
            matches!(self.kind, Kind::Value(ValueType::Float)),
            "only a float gives a decay"
        );
        self.decay = Some(way);
        self
    }

    /// The same parameter, which Polars takes as a scalar and refuses to be given anything else,
    /// as `shift`'s `n` is.
    const fn reading_a_scalar(mut self, how: ScalarForm) -> Self {
        self.scalar_form = Some(how);
        self
    }

    /// The same parameter, which also takes Python's `None` as a value of its own,
    /// `Value::None`.
    const fn or_none(mut self) -> Self {
        self.takes_none = true;
        self
    }

    /// The same parameter of many, which Python takes only as a list: it refuses one item that is
    /// not in a list.
    const fn as_a_list_alone(mut self) -> Self {
        self.takes_a_list_alone = true;
        self
    }

    /// The same parameter, of which Python also takes `form`, which the catalogue does not offer
    /// yet.
    const fn without_the_form(mut self, form: LaterForm) -> Self {
        self.later_form = Some(form);
        self
    }

    /// The same parameter, of the columns and dtypes of a reader, which parses no text of its
    /// file into the dtypes `unread`.
    const fn reading_no(mut self, unread: &'static [UnreadDtype]) -> Self {
        self.unread_dtypes = unread;
        self
    }

    /// The same parameter, an `infer_schema_length`, of which its reader refuses what `limit`
    /// names.
    const fn limited(mut self, limit: LengthLimit) -> Self {
        assert!(
            matches!(self.kind, Kind::Value(ValueType::Integer)),
            "only an integer is limited"
        );
        self.length_limit = Some(limit);
        self
    }

    /// The same parameter, which Python takes only by its name: it follows a
    /// bare `*` or a starred parameter in Python's signature.
    const fn keyword_only(mut self) -> Self {
        self.keyword_only = true;
        self
    }

    /// The same parameter, whose expressions write columns.
    const fn writing(mut self) -> Self {
        self.writes = Writes::Columns;
        self
    }

    /// The same parameter with the role it plays beside the value its method follows.
    const fn with_role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    /// Python's name for the parameter.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// How the parameter must be a scalar, where Polars takes it as one: it is refused the rows
    /// and a count of values.
    #[must_use]
    pub const fn scalar_form(&self) -> Option<ScalarForm> {
        self.scalar_form
    }

    /// What the parameter holds.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        self.kind
    }

    /// How many of its kind the parameter holds.
    #[must_use]
    pub const fn shape(&self) -> Shape {
        self.shape
    }

    /// Whether a step gives the parameter: Python requires it, or a step always gives at least
    /// one of it, or of it and the parameters that stand for it, as `fill_null`'s `value` and
    /// `reinterpret`'s `signed` are given and the parameter in place of each is given instead.
    /// What is offered is judged with it given.
    #[must_use]
    pub const fn is_needed(&self) -> bool {
        matches!(self.default, ParameterDefault::Required)
            || self.at_least_one
            || matches!(self.decay, Some(way) if way.is_the_default())
    }

    /// What the parameter holds when it is not given, as Python writes it.
    /// [`ParameterDefault::value`] parses it as a value.
    #[must_use]
    pub const fn default(&self) -> ParameterDefault {
        self.default
    }

    /// The part the parameter plays in the grouping of its step, if it plays one.
    #[must_use]
    pub const fn grouper(&self) -> Option<Grouper> {
        self.grouper
    }

    /// What the parameter's expressions are bodies over, where each of them is a body: an
    /// expression that stands in a scope of its own.
    #[must_use]
    pub const fn body(&self) -> Option<Body> {
        self.body
    }

    /// What the call makes of what the parameter's body gives, where it is a body over the
    /// elements of each sub-list or sub-array.
    #[must_use]
    pub const fn body_gives(&self) -> BodyGives {
        self.body_gives
    }

    /// The role of the parameter beside the receiver.
    #[must_use]
    pub const fn role(&self) -> Role {
        self.role
    }

    /// Whether the expressions the parameter holds write columns.
    #[must_use]
    pub const fn writes(&self) -> Writes {
        self.writes
    }

    /// The stars of the parameter in Python's signature, if it has any: `*name`
    /// takes the rest of the arguments by position and `**name` the rest by
    /// name.
    #[must_use]
    pub const fn variadic(&self) -> Option<Variadic> {
        self.variadic
    }

    /// The expression parameters whose values are cast to the dtype this parameter holds,
    /// empty for a parameter that casts none.
    #[must_use]
    pub const fn casts(&self) -> &'static [&'static str] {
        self.casts
    }

    /// What the parameter is given as many values as, or one, if Polars holds it to a number.
    #[must_use]
    pub const fn as_many_as(&self) -> Option<AsManyAs> {
        self.as_many_as
    }

    /// The expression parameter that makes the cast of this one non-strict when it is given.
    #[must_use]
    pub const fn non_strict_beside(&self) -> Option<&'static str> {
        self.non_strict_beside
    }

    /// Whether a scalar receiver is broadcast to the many values the parameter is given,
    /// so that the method gives as many: Polars broadcasts the receiver against the operand. It is
    /// a fact about the method in Polars, apart from how a numeric literal without an explicit
    /// dtype adapts, which the role says. True for every expression parameter but those that take
    /// a scalar only or list the values they take.
    #[must_use]
    pub const fn broadcasts(&self) -> bool {
        self.broadcasts
    }

    /// Whether the editor offers the parameter: it lists it among the options a method can be
    /// given, and the engine says what words it may be set to. A parameter that is not offered
    /// is in the catalogue for Python's signature alone, and nothing that sets it changes what
    /// a step does.
    #[must_use]
    pub const fn offered(&self) -> bool {
        self.offered
    }

    /// The Boolean option of the same entry that makes the pattern a literal string where it is
    /// true, if there is one: Polars' `literal`. The string of a pattern whose option is true is
    /// not parsed as a regular expression, so it is never refused for being no pattern. The
    /// separator of a split, an expression, has it too: a string literal is then a pattern where
    /// the option is false.
    #[must_use]
    pub const fn literal_parameter(&self) -> Option<&'static str> {
        self.literal_parameter
    }

    /// The table parameter of the same entry whose columns the parameter reads, as
    /// `join`'s `right_on` reads those of `other`; `None` where it reads the columns of the table
    /// the step begins with, or of both tables, as `join`'s `on` does.
    #[must_use]
    pub const fn columns_of(&self) -> Option<&'static str> {
        self.columns_of
    }

    /// Whether the groups of the pattern name the fields of the struct the method gives, as
    /// `str.extract_groups` makes of a pattern, so that the dtype of what it gives depends on the
    /// pattern given and not on the dtype it follows alone.
    #[must_use]
    pub const fn names_the_fields_of_the_result(&self) -> bool {
        self.names_the_fields_of_the_result
    }

    /// Whether a scalar receiver is broadcast to the many values the parameter is given
    /// where a window follows too, as it is where the expression is selected: false for the
    /// components of `dt.replace`, whose widened value a window refuses.
    #[must_use]
    pub const fn broadcasts_in_a_window(&self) -> bool {
        self.broadcasts_in_a_window
    }

    /// Whether the string the parameter holds is a JSON path, which the editor asks the engine to
    /// compile, as `json_path_match`'s `json_path` is.
    #[must_use]
    pub const fn is_json_path(&self) -> bool {
        self.json_path
    }

    /// Whether the time zone the parameter holds may be `None`: no time zone at all, which a naive
    /// `Datetime` has, as `replace_time_zone` takes a time zone off with.
    #[must_use]
    pub const fn takes_no_time_zone(&self) -> bool {
        self.takes_no_time_zone
    }

    /// Whether the parameter takes Python's `None` as a value of its own, `Value::None`, which
    /// differs from the parameter left out.
    #[must_use]
    pub const fn takes_none(&self) -> bool {
        self.takes_none
    }

    /// Whether Python takes the parameter of many only as a list, and refuses one item that is
    /// not in a list, as `new_columns` of `scan_csv` refuses a string.
    #[must_use]
    pub const fn takes_a_list_alone(&self) -> bool {
        self.takes_a_list_alone
    }

    /// The form of an argument that Python takes and the catalogue does not offer yet, or `None`
    /// where the catalogue offers each form of the parameter.
    #[must_use]
    pub const fn later_form(&self) -> Option<LaterForm> {
        self.later_form
    }

    /// The dtypes into which the reader whose columns and dtypes the parameter holds parses no
    /// text of its file.
    #[must_use]
    pub const fn unread_dtypes(&self) -> &'static [UnreadDtype] {
        self.unread_dtypes
    }

    /// What the reader refuses of the `infer_schema_length` that the parameter holds, or `None`
    /// for another parameter.
    #[must_use]
    pub const fn length_limit(&self) -> Option<LengthLimit> {
        self.length_limit
    }

    /// What a list literal that the parameter, an expression, also takes holds, as `gather`'s
    /// `indices` and `hist`'s `bins` do; `None` where it takes none.
    #[must_use]
    pub const fn list_items(&self) -> Option<ListItems> {
        self.list_items
    }

    /// The method that parses the expression the parameter holds as a duration string where it is
    /// a string literal, which Polars is asked to run it on: `truncate`'s `every`, `round`'s and
    /// `offset_by`'s `by`.
    #[must_use]
    pub const fn duration_string(&self) -> Option<DurationUse> {
        self.duration_string
    }

    /// Whether a numeric literal without an explicit dtype that is given to the parameter takes the
    /// dtype of a numeric value the method follows and, beside any other dtype, is refused by
    /// Polars as ambiguous where a numeric literal of a dtype is not.
    #[must_use]
    pub const fn adapts_to_numeric_only(&self) -> bool {
        self.adapts_to_numeric_only
    }

    /// The expression parameter with which this one shares a supertype, if there is one.
    #[must_use]
    pub const fn shares_a_dtype_with(&self) -> Option<&'static str> {
        self.shares_a_dtype_with
    }

    /// The optional expression parameter this one is given in place of, when Python takes one of
    /// the two and refuses both: the parameter named is then not given.
    #[must_use]
    pub const fn in_place_of(&self) -> Option<&'static str> {
        self.in_place_of
    }

    /// The way of giving a decay that the parameter is, where it is one of the four of which an
    /// exponentially weighted method takes exactly one.
    #[must_use]
    pub const fn decay(&self) -> Option<Decay> {
        self.decay
    }

    /// Whether Python takes the parameter only by its name, because it follows
    /// a bare `*` or a starred parameter in Python's signature. A starred or
    /// double-starred parameter is not one: it takes what Python gives it
    /// without a name.
    #[must_use]
    pub const fn is_keyword_only(&self) -> bool {
        self.keyword_only
    }
}

/// Whether an entry can be part of a lazy plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Laziness {
    /// It works on a lazy frame.
    Lazy,
    /// It needs the data collected first.
    NeedsCollect,
}

/// Where a catalogue entry acts in a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// An expression method.
    Expression,
    /// A step on a frame.
    Frame,
    /// The call that groups, which begins a grouped step.
    Grouping,
    /// A call within a grouped step.
    GroupedStep,
    /// The call that finishes a grouped step, which gives a frame.
    GroupedEnd,
    /// An expression made from the function's arguments.
    Function,
    /// The `when` that is the root of a `when-then-otherwise` expression.
    Condition,
    /// A call within a `when-then-otherwise` expression.
    ConditionStep,
    /// The end of a `when-then-otherwise` expression, which gives an expression.
    ConditionEnd,
    /// A reader entry: a call of it reads a file and gives the table of the start of a query.
    Reader,
    /// A writer entry: a call of it writes the table of the last step of a query to a file.
    Writer,
}

/// One Polars operation the editor can offer.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    id: EntryId,
    family: Family,
    accepts: &'static [Dtypes],
    parameters: &'static [Parameter],
    laziness: Laziness,
    kind: EntryKind,
}

impl Entry {
    /// The entry's identifier.
    #[must_use]
    pub const fn id(&self) -> EntryId {
        self.id
    }

    /// What the entry is applied to.
    #[must_use]
    pub const fn applies(&self) -> Applies {
        match self.kind {
            EntryKind::Expression => Applies::Expression,
            EntryKind::Frame | EntryKind::Grouping => Applies::Frame,
            EntryKind::GroupedStep | EntryKind::GroupedEnd => Applies::Grouped,
            EntryKind::Function => Applies::Function,
            EntryKind::Condition | EntryKind::ConditionStep | EntryKind::ConditionEnd => {
                Applies::Condition
            }
            EntryKind::Reader => Applies::Reader,
            EntryKind::Writer => Applies::Writer,
        }
    }

    /// The family the entry is swapped within.
    #[must_use]
    pub const fn family(&self) -> Family {
        self.family
    }

    /// The dtypes an expression method accepts on the expression it follows.
    /// Empty for steps and functions.
    #[must_use]
    pub const fn accepts(&self) -> &'static [Dtypes] {
        self.accepts
    }

    /// The parameters, in Python's order.
    #[must_use]
    pub const fn parameters(&self) -> &'static [Parameter] {
        self.parameters
    }

    /// The parameter named `name`, where the entry has one of that name.
    #[must_use]
    pub fn parameter(&self, name: &str) -> Option<&'static Parameter> {
        self.parameters
            .iter()
            .find(|parameter| parameter.name() == name)
    }

    /// The parameter whose expression is the body of the elements or of the values of groups, and
    /// what it is evaluated over, where the entry has one. The items of a struct body are no such
    /// body: [`takes_struct_items`](Self::takes_struct_items) says those.
    #[must_use]
    pub fn body_parameter(&self) -> Option<(&'static Parameter, Body)> {
        self.parameters.iter().find_map(|parameter| {
            Some((
                parameter,
                parameter
                    .body()
                    .filter(|body| *body != Body::StructFields)?,
            ))
        })
    }

    /// Whether the entry takes the items of a struct body: see [`Body::StructFields`].
    #[must_use]
    pub fn takes_struct_items(&self) -> bool {
        self.parameters
            .iter()
            .any(|parameter| parameter.body() == Some(Body::StructFields))
    }

    /// The parameters whose expressions are the keys of the grouping that a step of this entry
    /// begins, in Python's order; none for any other entry.
    pub fn key_parameters(&self) -> impl Iterator<Item = &'static Parameter> {
        self.parameters
            .iter()
            .filter(|parameter| parameter.grouper() == Some(Grouper::Key))
    }

    /// The parameter that names the index column of the windows that a step of this entry groups
    /// by, if it groups a table by windows.
    #[must_use]
    pub fn index_parameter(&self) -> Option<&'static Parameter> {
        self.parameters
            .iter()
            .find(|parameter| parameter.grouper() == Some(Grouper::Index))
    }

    /// Whether a step of this entry groups a table by windows over an index column.
    #[must_use]
    pub fn groups_by_windows(&self) -> bool {
        self.index_parameter().is_some()
    }

    /// Whether the entry can be part of a lazy plan.
    #[must_use]
    pub const fn laziness(&self) -> Laziness {
        self.laziness
    }

    /// The kind of operation this entry represents.
    #[must_use]
    pub const fn kind(&self) -> EntryKind {
        self.kind
    }
}

/// Every entry of the catalogue, ordered by identifier.
#[must_use]
pub fn entries() -> &'static [Entry] {
    entries::ENTRIES
}

/// The entry with identifier `id`, if the catalogue has one.
#[must_use]
pub fn entry(id: &str) -> Option<&'static Entry> {
    entries::ENTRIES
        .binary_search_by(|entry| entry.id.0.cmp(id))
        .ok()
        .map(|at| &entries::ENTRIES[at])
}

pub use engine_compatibility::compatibility_digest;

/// The entry that aggregates an expression over a window of each row of an index column. Each call
/// of it gives one value for each row, whatever it follows.
pub const EXPR_ROLLING: &str = "Expr.rolling";
