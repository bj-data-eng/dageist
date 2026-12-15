//! Diagnostic identities and reasons shared across engine boundaries.

use std::fmt;

/// Who refused an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalSource {
    /// Polars, as the tables recorded it, at this stage.
    Polars(Stage),
    /// A rule Polars does not hold.
    Rule(Rule),
    /// The shape of an expression: a step is not part of one, a method needs
    /// a value before it, a link needs its condition.
    Structure,
}

/// Why an entry may not stand at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    source: RefusalSource,
    reason: String,
}

impl Refusal {
    /// Creates a refusal with its diagnostic source and the reason to display.
    #[must_use]
    pub const fn new(source: RefusalSource, reason: String) -> Self {
        Self { source, reason }
    }

    /// Creates a refusal due to expression structure.
    #[must_use]
    pub fn structure(reason: impl Into<String>) -> Self {
        Self::new(RefusalSource::Structure, reason.into())
    }

    /// Creates a backend refusal from its stage and reason.
    #[must_use]
    pub const fn backend(stage: Stage, reason: String) -> Self {
        Self::new(RefusalSource::Polars(stage), reason)
    }

    /// Who refused it.
    #[must_use]
    pub const fn source(&self) -> RefusalSource {
        self.source
    }

    /// The reason: Polars' message when Polars refused, the rule's statement
    /// when a rule did.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl std::error::Error for Refusal {}

/// Where Polars refused a combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// When it built the plan or worked out its schema, before any data.
    Schema,
    /// When it ran on a few rows, though its schema was fine. This is a
    /// mistake the schema alone does not show.
    Rows,
    /// When it ran on a table with no rows, though it ran on rows.
    Empty,
}

impl Stage {
    /// Every stage, in the order Polars meets them.
    pub const ALL: [Self; 3] = [Self::Schema, Self::Rows, Self::Empty];

    /// The word the tables use.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Schema => "schema",
            Self::Rows => "rows",
            Self::Empty => "empty",
        }
    }
}

/// A rule that holds wherever it applies, whatever Polars does.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// A pivot's aggregate gives one value for each group.
    PivotAggregateGivesOneValue,
    /// A `having`'s predicate gives one value for each group, as an aggregate does that is no list:
    /// what gives the values of the group is a list that Polars cannot cast to a `Boolean` when it
    /// runs the rows.
    HavingGivesOneValue,
    /// A `having`'s predicate is a value Polars casts to a `Boolean` to keep a group or not where
    /// it stands alone: a `Boolean`, a number, or null. Text, a date, a list, a struct and the rest
    /// it refuses when it runs the rows, and beside another predicate, which Polars combines it with
    /// as a filter's are, it must be a `Boolean`.
    HavingCastsToBoolean,
    /// The columns a group by gives are named differently: its keys and its aggregates, each named
    /// by the column its chain reads or by the name it is given, and Polars refuses two of one name.
    GroupedNamesAreDistinct,
    /// A filter's only predicate is one column: an expression that gives several, as the unnest of a
    /// struct of several fields does, or none, as the unnest of a struct of no field does, is
    /// refused there, and taken beside another predicate.
    OneColumnIsNeeded,
    /// The columns that the items of a select or of `with_columns` write are named differently,
    /// as the fields that an unnest and a field read write are named by the fields.
    WrittenNamesAreDistinct,
    /// The predicate of a condition is a `Boolean`.
    ConditionPredicateIsBoolean,
    /// The predicate of a `filter` is a `Boolean`, and so is what a condition
    /// in it gives.
    FilterPredicateIsBoolean,
    /// `polars.element` stands only in a pivot's aggregate.
    ElementOnlyInPivotAggregate,
    /// An exponentially weighted method over the rows is given exactly one of `com`, `span`,
    /// `half_life` and `alpha`, in its range: Python refuses none given, more than one and a number
    /// outside the range of its way before Polars is asked, whatever the values.
    EwmDecayIsValid,
    /// The key an exponentially weighted method of a length of time follows is given as many values
    /// as the values the method follows: Polars refuses a key of one value beside many values, of
    /// many beside one, and of another count beside any, as of another length, in both its
    /// engines, on a table with rows or none.
    EwmKeyMatchesTheValues,
    /// A moment or a length of time made of numbers typed in is no part of a join's key: Polars
    /// makes a literal of the call and names it by an alias, which a key may not hold anywhere.
    FoldedFunctionIsNoJoinKey,
    /// A field that a method reads or drops is one of the fields of the struct it follows, which the
    /// walk knows: Polars refuses a name that is none, one that was renamed or dropped before.
    FieldIsOfTheStruct,
    /// The names given to the fields of a struct are as many as its fields where it is renamed, or as
    /// the places of the array it is made of, and no two fields of a struct are named alike.
    FieldNamesFitTheStruct,
    /// No two names given to the fields of a struct that a list or an array is made are alike. This
    /// is stricter than Polars by design, and the rule can go once a release of Polars refuses these
    /// names itself.
    ///
    /// Polars 2.2.0 accepts them, though `polars.struct` and `struct.rename_fields` refuse the same
    /// names, and the struct it builds is inconsistent: its dtype and its series hold two fields of
    /// one name, `struct.field` reads the first and a row's value holds both, `struct.unnest` is
    /// refused after the plan accepted it (the Python binding keeps the first), and `clear`,
    /// `pl.concat` and a streaming query panic. The open pull request pola-rs/polars#30725, "Make
    /// struct dtypes valid by construction", makes the dtype refuse duplicate names. The test
    /// `polars_accepts_a_list_made_a_struct_of_a_name_given_twice_and_builds_one_that_disagrees_with_itself`
    /// shows it on the vendored Polars.
    ToStructNamesAreDistinct,
    /// A list typed in is of the dtype of a list or of nothing: Python builds it as the one value of
    /// a series of that dtype, and refuses the dtype of one value, a whole number or a text, given
    /// to it, before it asks Polars, whatever the elements, on a table with rows or none.
    TypedListIsGivenAListDtype,
    /// The elements of a list typed in, given the dtype of a list, are each of a kind that dtype
    /// reads: Python's constructor refuses a number with a fraction given to whole numbers, a text
    /// given to numbers or flags and a whole number or a flag given to text, whatever the value, on
    /// a table with rows or none. A value of the kind the dtype reads, one too wide for it or a
    /// text that is no moment, is for the value to say. A text given to a length of time is refused
    /// too, which is stricter than Python, where it is read as a null, silently.
    TypedListElementsFitTheirDtype,
    /// The elements of a list typed in without a dtype are read as one: Python types the list by
    /// its first element that is not null and refuses a later one it cannot read as that dtype, a
    /// text beside numbers, a number with a fraction before a whole number that follows a null, any
    /// other kind beside a null, whatever the values, on a table with rows or none.
    TypedListMeetsOneDtype,
    /// A join pairs no two output column names twice: the keys of each side
    /// are named by the column they read, and a key that repeats the name of
    /// an earlier one, beside a key on the other side that repeats the name it
    /// was paired with, makes the same pair again.
    JoinKeyNamesAreNotRepeated,
    /// A duration typed in, where a method reads a text as one, is a duration string Polars reads.
    DurationIsValid,
    /// A method of the `list` or the `arr` namespace is run on an element dtype that Polars has
    /// an implementation of it for: for the others it panics where the rows run.
    ElementDtypeIsImplemented,
    /// A method whose answer depends on the element dtype of a list or an array is run on one the
    /// tables are measured for: for another Polars is not asked, and may panic.
    ElementDtypeIsMeasured,
    /// The angle of a point is not asked of a struct, as the `y` or as the `x` of `arctan2`: Polars
    /// reads the `y` as numbers and overflows its stack where a row of a struct holds a value, which
    /// ends the process in both its engines, and panics where it unwraps the cast of a struct given as
    /// the `x`. A table with no row, and a struct that is null in every row, give nothing.
    AngleIsNotOfAStruct,
    /// An append that is told not to upcast is given the dtype it follows: Polars joins two columns of
    /// one dtype and refuses two that differ, a number typed in without a dtype among them.
    AppendWithoutUpcastMeetsOneDtype,
    /// The expressions that `concat_arr` gathers into an array are of one dtype, to the unit, the
    /// zone and the precision they are counted in, as Polars reads their dtypes before the rows: the
    /// widths of the arrays among them may differ, and the array is as wide as all of them together.
    ConcatArrMeetsOneDtype,
    /// The template `format` writes holds one `{}` place for each expression it is given and no other
    /// place, with a brace written as itself by doubling it: Polars refuses a place without an
    /// expression, an expression without a place and a brace that opens or closes nothing, when the
    /// call is built.
    FormatPlacesAreTheArguments,
    /// The offset and the length of the first values, the last values and a part of an array that are
    /// cut as an array, which is what `as_array` is set for, are constant whole numbers: Polars reads
    /// them from the expressions as they are typed, refuses a column, a number with a fraction typed in
    /// without a whole number dtype, a text or a null when it builds the expression, saying that the
    /// offset or the length must be a constant whole number, and panics where one is a calculation by an
    /// operator that it cannot subtract, a sum or a product of numbers typed in, or a difference past the
    /// whole numbers.
    ArrayCutIsOfAConstant,
    /// A place typed in as a whole number that `get` reads of each array, and that is not given a null
    /// where it lies beyond the array, lies within the width of the array: Polars refuses a place
    /// beyond it, as `get(3)` and `get(-4)` of arrays of three, where it reads the schema.
    ArrayPlaceIsInTheWidth,
    /// The first values, the last values and a part of an array whose elements are moments, dates,
    /// times, lengths of time or decimals are not cut as an array, which `as_array` sets: Polars
    /// gives the schema of the array it makes the dtype of its elements, and the rows of it the
    /// whole numbers they are stored as.
    ArrayCutKeepsItsDtype,
    /// The place that `get` reads of each list or array is a whole number, as it is where Polars
    /// casts what it is given: a struct is the one dtype it panics on, where the rows run, by an
    /// unwrap of the cast that failed.
    PlaceIsNotAStruct,
    /// Arrays that meet and give an array are of one width, which is known: Polars refuses to add
    /// arrays of two widths, and to multiply them by their positions when it works out the schema; it
    /// refuses to join them into a list only where the rows run, and takes them on a table with none.
    /// It gives a list where it fills one with the other.
    ArraysMeetAtOneWidth,
    /// The least and the greatest value of a dtype, `lower_bound` and `upper_bound`, are not asked of a
    /// number typed without a dtype, or what keeps it open: Polars cannot say the bound of the open
    /// dtype `dyn int` or `dyn float`, and refuses it when it plans the step, whatever the values, in
    /// both its engines, on a table with rows or none. Give the number a dtype, or ask a column.
    BoundNeedsADtype,
    /// Where `maintain_order` keeps the order of the groups, a key of a group by gives one value or
    /// as many as the table has rows: Polars refuses a key that takes some of the values, as the
    /// first of them or those that are not null, for lengths that differ.
    KeptOrderNeedsKeysOfTheRows,
    /// A group by that goes on to count its groups has a key that depends on the table, or keys that
    /// are one value each. A key depends on the table where it reads a column, selects columns, takes
    /// the table's length, stands in a window over the table's rows or a rolling window, or takes a
    /// field of a struct. Where no key depends on the table and one is not one value, as a range, a
    /// repeat, a linear space, a connected list, a literal's head or the unnested value counts of a
    /// literal are not, and every aggregate reads no column either, as the count of the groups does,
    /// Polars' streaming engine sizes the groups from a column of the table it has pruned to none, and
    /// panics. The engine asks Polars' own analysis of each key against the table the step reads where
    /// it builds the group by, and a key Polars cannot resolve is not one value, so the refusal is the
    /// engine's, given before Polars is asked, and the walk guesses nothing of it.
    GroupKeysDependOnTheTable,
    /// A window stands in the keys or the aggregates of a group by whose keys and aggregates read no
    /// column of the table. Polars' streaming engine plans such a group by from a table it has
    /// pruned to no column, and a window it plans there is given the rows of no column to size it
    /// by: where an aggregate holds the window and the keys make more groups than the table has
    /// rows, it reads past what it holds and ends its process, and where a key is the window, the
    /// keys it gives are values it never wrote. The engine asks Polars' own analysis of the keys,
    /// the conditions and the aggregates against the table the step reads, and the refusal is the
    /// engine's, given before Polars is asked.
    GroupWindowReadsTheTable,
    /// The flags a call takes for each key, `reverse` of `top_k_by`, `bottom_k_by` and the steps
    /// `top_k` and `bottom_k`, and `descending` and `nulls_last` of `arg_sort_by`, `sort_by` and the
    /// step `sort`, are one flag, which is the flag of every key, or a list with one flag for each
    /// key, each true or false: Python's `extend_bool` refuses a list of another length, `the length
    /// of `reverse` (1) does not match the length of `by` (2)`, and its binding a flag of the list
    /// that is not set, `'None' is not an instance of 'bool'`, before it asks Polars, whatever the
    /// rows, in both its engines, on a table with rows or none.
    KeyFlagsAreOneForEachKey,
    /// A join's own key, and the key of a window in what a group by evaluates in `agg` or `having`
    /// (what the window groups by, and what it orders by), is elementwise: it holds no aggregate beside a column,
    /// no column compared with a null, no comparison of missing values of a column of whole numbers
    /// with a literal that is a number with a fraction or a whole number that its dtype cannot hold,
    /// as Polars reads the literal, and no replacement of values that are not literals.
    KeyIsElementwise,
    /// In what a group by evaluates in `agg` or `having`, a literal that a method maps or whose
    /// values it replaces is given no values beside it: neither the values of the group nor, for
    /// the methods that replace, and in a `having` for the others, one value that an aggregate
    /// gave. Polars cannot replace a literal by values for each row, and refuses a map of one value
    /// beside many as of another length.
    LiteralBesideValuesInAGroup,
    /// A value made of literals alone, or that reads a whole number other than an `Int32`, is not
    /// looked up with `is_in` in a list gathered from numbers typed without a dtype, as a repeat of
    /// one is, or what the calls that keep it open make of it, nor in what the calls that keep a
    /// list make of such a list: Polars makes the set it looks a value of literals up in as a
    /// series of the open dtype, which it cannot make, and panics. The open numbers fall back to an
    /// `Int32`, which a whole number of another dtype is refused beside, or panics beside where a
    /// group by or a window runs it in memory. Give the numbers a dtype, or cast the column to an
    /// `Int32`. A list kept open by `list.head`, `explode` or `concat_list` is not held yet, for
    /// the catalogue holds none of them.
    LookupListIsTyped,
    /// A parameter that Polars reads as one value is given one: not the rows, not a count of values
    /// that the data or the arguments decide, and, for the places a shift and a difference look back
    /// by and the value a shift fills with, not one value that a method took of one value.
    ParameterTakesOneValue,
    /// A pattern is a regular expression Polars can compile, unless the text is plain text by a
    /// flag such as `literal`.
    PatternIsValid,
    /// A range or a repeat typed in is one Polars can make and cut: a step other than nothing, an
    /// interval of the length of time its bounds are read in, bounds the dtype holds, a count that is
    /// not below nothing and, of it, no length below nothing to cut any value by; and the number of
    /// values an extension adds, which is a whole number from nothing up.
    RangeIsValid,
    /// A replacement is given as many new values as old ones, or one, and a strict one a
    /// default of as many values as what it follows, or one.
    ReplacementValuesMatchInNumber,
    /// The key a rolling window of a length of time follows is given as many values as the values
    /// the window follows: where those hold any, Polars refuses a key of one value beside many
    /// values, of many beside one, and of none beside any, in both its engines, on a table with
    /// rows or none; where they hold none, as on a table with no rows or after a condition that
    /// keeps no row, it takes a key of any number of values, which it does not read.
    RollingKeyMatchesTheValues,
    /// The values a window must hold for it to give one are no more than the window's own: Polars
    /// refuses a `min_samples` above the `window_size` for the sum, the smallest, the largest, the
    /// mean, the median, the standard deviation, the variance, a quantile and a rank, whatever the
    /// values, in its in-memory engine, and in its streaming engine where the values the window
    /// follows hold any; where they hold none, as on a table with no rows or after a condition that
    /// keeps no row, its streaming engine gives nothing. It gives nothing for the skew and the
    /// kurtosis.
    RollingMinSamplesFitsTheWindow,
    /// The mean, the median, a quantile, the standard deviation and the variance of the values in a
    /// window are not asked of a struct: Polars casts the struct to numbers field by field and
    /// panics where it reads the rows, whatever the window, the key and the fields.
    RollingValuesAreNotAStruct,
    /// `sample` is given `n` or a `fraction`, and not both: Python refuses both with `cannot specify
    /// both `n` and `fraction`` before it asks Polars, whatever the values, the receiver, the table
    /// and the engine, on a table with rows or none, even where both are 0, in the method of an
    /// expression and in the method of a list alike. A call given neither takes one value, and a
    /// null typed in is given.
    SampleTakesNOrAFraction,
    /// A struct is filled by a strategy that goes forward or backward: the others, the smallest, the
    /// largest, the mean, zero and one, Polars refuses where the struct holds a null and does
    /// nothing with where it holds none.
    StructIsFilledForwardOrBackward,
    /// Arithmetic with a struct needs its fields to be numbers: Polars refuses `abs`, `neg`, `sign`,
    /// `clip` and `pow` of a struct whatever its fields are, and the operators of one that has a
    /// field of text, a date, a moment or a time.
    StructArithmeticNeedsNumbers,
    /// A time zone is one Polars reads: a name of the time zone database, or a fixed offset, and not
    /// the selector `*` for the moment a method of text makes, which Polars refuses where it reads a
    /// row or a format with no offset is given, and gives nulls of for a call that is not strict.
    TimeZoneIsValid,
    /// The operands of a comparison, a difference, a fill and the bounds of an interval, the values of
    /// a condition, and the new values of a replacement and its default, where they are moments, are in
    /// one time zone: Polars finds no dtype that two zones have in common.
    MomentsShareAZone,
    /// The keys that `unique` compares the rows by, where they are typed in as a list, are at least
    /// one: Polars refuses a list of none, `at least one key is required in a group_by operation`,
    /// when it collects the rows, whatever they are, and its streaming engine panics on it where
    /// `keep` is `any`, which is its default, or `first`, in either order of the rows; where `keep` is
    /// `last` or `none` the streaming engine gives the error the in-memory engine does. A call given no
    /// list compares the rows by every column.
    UniqueKeysAreNotEmpty,
    /// A key of `unique` is not a number or a flag written alone: Python reads the keys of `subset` as
    /// column names, selectors and expressions, and refuses a number, a float or a flag that is none of
    /// them, `cannot turn 'int' into selector`, before it asks Polars, whatever the rows. A literal
    /// given a dtype is an expression, and so is one that is not written alone.
    UniqueKeyIsNotABareValue,
    /// `fill_null` is given a value or a strategy, and not both and not neither: Python refuses both,
    /// `cannot specify both `value` and `strategy``, and neither, `must specify either a fill `value` or
    /// `strategy``, before it asks Polars, whatever the rows, in the method of an expression and in the
    /// step alike. A `limit` given alone is neither, and is said so.
    FillNullTakesAValueOrAStrategy,
    /// A `limit` of `fill_null` is given beside the strategy `forward` or `backward`, which are the
    /// strategies it bounds: Python refuses it beside any other strategy, and beside a value,
    /// `can only specify `limit` when strategy is set to 'backward' or 'forward'`, before it asks
    /// Polars, whatever the rows.
    FillNullLimitNeedsADirection,
    /// The dtype shifted and the dtype of the fill have none in common. A list, an array, a struct,
    /// a binary, a categorical or an enum is not shifted with a number written without a dtype; a
    /// binary, a categorical or an enum is shifted with no fill, a text, a null of the dtype Null or
    /// a value of its own dtype, and with no number, flag, decimal, date, time of day, moment,
    /// length of time, list, array or struct, written in or given a dtype, nor a null of such a
    /// dtype; and a value of a binary, a categorical or an enum fills no column but a text, a
    /// column of the dtype Null and one of its own dtype. Polars' development branch refuses all of
    /// these when it plans the shift, except a struct shifted with a number written without a
    /// dtype, which it plans as the dtype of the number, an upcast it marks to raise an error in
    /// 3.0; Polars 2.2.0 does not refuse any of them when it plans the shift, and when it runs it
    /// refuses some, panics on some and gives a column for others. A list, an array or a struct
    /// shifted with a value of a class of the tables is left to the tables, which refuse a text as
    /// the fill of a list or an array, as Polars does.
    ShiftFillMeetsTheShiftedDtype,
    /// The indices of a `gather` are whole numbers: Polars refuses indices of any other dtype,
    /// `gather` indices must have integer dtype, when it plans the step, whatever the rows, in both
    /// its engines. A list of whole numbers typed in is a series of 64-bit whole numbers, so it is
    /// never refused.
    GatherIndicesAreWholeNumbers,
    /// The step `explode` is given a column: Polars refuses a list of none, `no columns provided in
    /// explode`, when it plans the step, whatever the rows, in both its engines.
    ExplodeTakesAColumn,
    /// A column of an `explode` is a list or an array: Polars refuses a column of any other dtype,
    /// `explode` operation not supported for the dtype, once it runs a row, in both its engines, and
    /// takes it where the table has no row, which the rule refuses all the same.
    ExplodeTakesListsAndArrays,
    /// A column of an `unnest` is a struct: Polars refuses a column of any other dtype when it plans
    /// the step, `invalid dtype: expected 'Struct'`, whatever the rows, in both its engines.
    UnnestTakesStructs,
    /// The columns an `unnest` gives are named once: the field of a struct that meets the name of a
    /// column the step keeps, of a field of another struct it unnests, or the name another field is
    /// given with the separator, makes a name twice. Polars plans the table with the name once, and
    /// refuses it when it runs, `column with name has more than one occurrence`, whatever the rows,
    /// in both its engines.
    UnnestFieldsMeetNoColumn,
    /// The names an `unpivot` gives its two columns are not the name of a column of the table, which
    /// the step reads as `on`, as `index` or leaves out, and are not one name: Polars refuses
    /// `duplicate column name` when it plans the step, whatever the rows, in both its engines. The
    /// names it gives them where it is given none are `variable` and `value`.
    UnpivotNamesMeetNoColumn,
    /// The columns an `unpivot` turns into the one column of values have a dtype in common, as Polars
    /// finds it by taking each after the ones before: a binary, a categorical or an enum has one with
    /// a text, the dtype Null and its own dtype, and with no other. Polars 2.2.0 and its development
    /// branch panic where they plan an `unpivot` of columns that have none, whatever the rows, in both
    /// its engines.
    UnpivotValuesShareADtype,
    /// The values a call meets are one value, which meets each of the others, or as many as one
    /// another: a count that the data or the arguments decide is not the table's rows, and not
    /// another such count it is not known to equal.
    ValuesMeetInCount,
    /// The holidays a business-day call is given are a list of dates: Polars refuses an expression of
    /// any other dtype, a number typed without a dtype, a null, a date, a list of another element or
    /// of lists, an array and the rest, when it works out the schema, `dtype of holidays list must
    /// be List(Date)`, whatever the rows, in both its engines, on a table with rows or none.
    HolidaysAreAListOfDates,
    /// A week mask is seven flags, Monday first, each true or false: Python reads a sequence of
    /// booleans of that length and refuses another length, `expected a sequence of length 7`, and a
    /// flag that is unset, `'None' is not an instance of 'bool'`, before it asks Polars, whatever the
    /// dates, on a table with rows or none.
    WeekMaskIsSevenFlags,
    /// A week mask has a day that counts: Polars refuses a mask of seven days that are all off when it
    /// collects the rows, not when it works out the schema, "`week_mask` must have at least one
    /// business day", in both its engines, on a table with rows or none.
    WeekMaskHasABusinessDay,
    /// A window is given a value as long as its group, which a count that the data or the
    /// arguments decide is not, nor the one value that a method took of one value, unless the window
    /// joins the values of a group or explodes them.
    WindowInputIsNotCounted,
    /// A window is given a value as long as its input, which a value of one row that a part widens is
    /// not.
    WindowInputIsNotWidened,
    /// `is_in` looks a value up in a list or an array, one for each value or one for all of them, or
    /// in a collection imploded, and not in a collection nested as deeply as the value it follows,
    /// as a column of its own dtype is.
    ///
    /// Python Polars 2.2.0 deprecates that form as ambiguous (pola-rs/polars#22149), asking for the
    /// collection imploded, and panics on one value looked up in another: `pl.lit(5).is_in(pl.lit(1))`
    /// builds a series of an unknown dtype that it does not support. The catalogue omits the form,
    /// as the list of its omitted forms records, and the tables
    /// never run it.
    IsInTakesAList,
    /// A moment made in nanoseconds of parts typed in is one that nanoseconds hold, and of nothing
    /// that the rows decide: Polars converts the parts with chrono, and unwraps the conversion of a
    /// moment that an `i64` of nanoseconds does not hold, which panics in every build.
    NanosecondMomentIsHeld,
    /// A moment that text is read as in nanoseconds, by a format Polars reads with its own parser,
    /// holds a year: that parser starts at the year 1 and sets another only for `%Y` and `%y`, a
    /// moment 64 bits of nanoseconds do not hold, which a build that checks overflow panics on and
    /// the release wraps into another, whatever the text.
    NanosecondMomentHasAYear,
    /// A text is padded with zeros to no more characters than Polars writes: it writes the zeros
    /// through a formatting width of 16 bits, and panics where the padding is wider than 65,535
    /// characters, in every build.
    ZfillWidthFits,
    /// A number typed without a dtype, or what keeps it open, is not divided by a null with `floordiv` or
    /// `truncdiv`, whether the null is typed in without a dtype, given the dtype `Null` or made of such nulls: Polars
    /// divides it through a kernel that borrows the null as a series of the dtype the open number falls
    /// back to, and panics where it is none, in both its engines. Divide a number of a dtype of its own,
    /// which the sum of an open number is, a column or an aggregate, or give the null a dtype.
    OpenNumberIsNotFloorDividedByANull,
    /// A date, a moment, a length of time or a time of day is not shifted with `shift` and filled with a
    /// number typed without a dtype, or what keeps it open, wherever it stands: Polars plans the shift as
    /// the dtype of what it shifts, builds the fill as another and its streaming engine panics where it
    /// reads the values, in some places and not in others. Give the fill a dtype, as
    /// `pl.lit(1, dtype=pl.Int64)` does, or fill nothing.
    MomentIsNotShiftedInAnOpenNumber,
    /// A struct is not the bound of the clip of a literal: Polars reads the struct as the bound of the
    /// number it clips through a kernel that borrows the number's series from it, and panics, in both its
    /// engines, where the literal is a number, and refuses the clip of a text, a flag or a null. Clip the
    /// struct's field, or clip a column.
    StructIsNoBoundOfALiteral,
    /// A struct is not filled with a number typed without a dtype, or what keeps it open, where it is a key
    /// of a group by: Polars fills it with a struct of the number and its streaming engine panics where the
    /// filled struct is a key of the groups, or refuses the cast of the number to a text field. Fill the
    /// struct with a struct, or fill its fields.
    StructKeyIsNotFilledWithANumber,
    /// The scale `to_decimal` is given is a whole number from nothing to 38, the digits of the decimal
    /// it makes: Python cannot pass a scale below nothing on as the unsigned whole number Polars asks
    /// for, and Polars refuses one above the precision it makes the decimal with, whatever the text,
    /// on a table with rows or none, in both its engines.
    DecimalScaleIsInRange,
    /// The base `to_integer` is given, where it is typed in, is a whole number that an unsigned
    /// whole number of 32 bits holds: Polars casts it to one, strictly, and refuses a base below
    /// nothing or past 4,294,967,295 whatever the text, on a table with rows or none, in both its
    /// engines. A base that is no base of a number, as 0, 1 and those above 36 are, it refuses only
    /// where it reads a text, which is for the data to say.
    IntegerBaseFitsThirtyTwoBits,
    /// The seed a method is given, where it is typed in, is a whole number from nothing: Python passes
    /// the seed of `hash`, `rank`, `rolling_rank`, `rolling_rank_by`, `sample`, `list.sample` and
    /// `shuffle` on as an unsigned whole number of 64 bits and refuses one below nothing before it asks Polars, whatever the
    /// values, the method of a rank and the engine, on a table with rows or none.
    SeedIsUnsigned,
    /// The path `json_path_match` is given, where it is typed in, is one Polars can compile: it compiles
    /// the path before it reads a row and refuses one it cannot, whatever the values, on a table with
    /// rows or none, in both its engines. A text that is no JSON, or holds nothing at a path that
    /// compiles, gives a null where the rows are read, which is for the data to say.
    JsonPathIsValid,
    /// The dtype `strptime` is given is `Date`, `Datetime` or `Time`: Python reads it to choose the
    /// method it calls, and refuses any other before it asks Polars, whatever the text.
    StrptimeDtypeIsATime,
    /// The format given to a method that reads text as a date or a moment, where it is exact, is one
    /// Polars can compile: it refuses a format with the hours or the minutes without the other, with
    /// the seconds and no hours, or with a 12-hour clock or a meridiem without the other, whatever the
    /// text, on a table with rows or none, in both its engines. A format that is not exact, and the
    /// format of a time of day, Polars does not compile so.
    TimeFormatIsReadable,
    /// A number typed in without a dtype is not given where Polars takes a list or an array of another
    /// expression: as the places `list.gather` takes, as the other array of `arr.dot`, or as the value
    /// that `list.concat` joins to an array. Polars refuses it, whatever the rows, in both its engines:
    /// for `list.gather` and `arr.dot` when it works out the schema, as a flat value where a list of
    /// whole numbers or an array is wanted; for `list.concat` when the step runs, even on a table with
    /// no rows, as a value of no supertype with the array, for it works out the schema as a list of an
    /// unknown dtype.
    FlatNumberIsNoList,
    /// A method that finds many texts at once, `extract_many` or `find_many`, is not asked for matches
    /// that overlap and for the match that starts first together: Python refuses the two flags set
    /// before it asks Polars, with "can not match overlapping patterns when leftmost == True", whatever
    /// the rows.
    OverlappingIsNotLeftmost,
    /// What `replace_many` replaces by, where it and the texts it replaces are both lists typed in, is
    /// one text or as many as the texts it replaces: Polars refuses any other length when it runs,
    /// with "can't broadcast", on a table with rows or none, in both its engines, and meets the
    /// lengths before it looks for a null. A null list typed in as either gives nulls before that,
    /// whatever the other holds. A list that an expression gives is no list typed in, and the rule
    /// judges no pair of which one is an expression: the rows decide the length of a list that an
    /// expression of the table's columns gives, and an expression that gives the same list on every
    /// table is left to Polars as well (#258).
    ReplacementListMeetsThePatterns,
    /// Where `replace_many` is given two lists typed in, no text among either holds a null once their
    /// lengths fit: Polars refuses one with "should not have nulls", whatever the rows. It takes the
    /// one null of a list of replacements beside no pattern, which is broadcast to nothing, and gives
    /// nulls where either list is a null list typed in, whatever the other holds. A list that an
    /// expression gives is no list typed in, and the rule judges no pair of which one is an
    /// expression: the rows decide what a list that an expression of the table's columns gives
    /// holds, and an expression that gives the same list on every table is left to Polars as well
    /// (#258).
    ReplacementListsHoldNoNull,
    /// `alias` is no part of a join's key, nor are `row_index`, `ones` and `zeros`, which Python
    /// makes with an alias: Polars refuses it wherever it stands in the key, whatever the rows, and
    /// says of an `alias` `'alias' is not allowed in a join key, use 'with_columns' first`. The
    /// name methods are no alias, and a key may hold them after a column it reads.
    AliasIsNoJoinKey,
    /// `name.keep` is asked of an expression that reads a column: Polars finds the name it keeps in
    /// the first column the expression reads, and refuses one that reads none, a number typed in,
    /// the count of rows or a range of numbers typed in, with "`name.keep_name` expected at least
    /// one column name", whatever the rows, in both its engines, on a table with rows or none.
    NameKeepNeedsAColumn,
    /// A column read by its place is one the table holds: `first` and `last` need a column, and
    /// `nth` is given places from minus the number of columns to one less than that number, unless
    /// `strict` is false and it leaves out the places the table does not hold. Polars refuses any
    /// other, "cannot get the n-th column when schema has m columns", whatever the rows.
    ColumnPlaceIsInTheTable,
    /// `ones` and `zeros` are given a dtype Python has a one or a zero for: a whole number, a
    /// float, `Boolean`, text, a decimal that holds the value, or a list or an array of them.
    /// Python has none for a date, a moment, a time of day, a length of time, `Null`, `Binary`,
    /// `Categorical`, `Enum` or a struct, and refuses it before it asks Polars, whatever the rows.
    /// A list or an array of a dtype that has none is taken by Python, which fills it with nulls.
    OneOrZeroFitsTheDtype,
    /// A pivot's aggregate reads the values it aggregates with `element()` and no column, by its
    /// name or by its place: Polars takes `first()` and `nth(0)`, `strict` set or not, there as it
    /// takes `element()`, and refuses every other form of `first`, `last` and `nth`, whatever the
    /// rows.
    PivotAggregateReadsNoColumn,
    /// `reinterpret` is given `signed` or a `dtype`, and not both and not neither. Python refuses
    /// both and neither, `reinterpret requires exactly one of `signed` or `dtype` to be specified`,
    /// before it asks Polars, whatever the receiver, the rows and the engine; a `signed` written as
    /// none is not given.
    ReinterpretTakesSignedOrADtype,
    /// A number typed without a dtype, or what keeps it open, is not reinterpreted: Polars keeps
    /// such a number in a dtype that is open, and refuses a `dtype` for it when it plans the step
    /// and a `signed` where the rows evaluate it. Give the number a dtype, as `pl.lit(1,
    /// dtype=pl.Int64)` does, cast it, or reinterpret a column or an aggregate.
    OpenNumberIsNotReinterpreted,
}

impl Rule {
    /// Every rule, in the order the tables list them.
    pub const ALL: [Self; 94] = [
        Self::AliasIsNoJoinKey,
        Self::AngleIsNotOfAStruct,
        Self::AppendWithoutUpcastMeetsOneDtype,
        Self::ArrayCutIsOfAConstant,
        Self::ArrayPlaceIsInTheWidth,
        Self::ArrayCutKeepsItsDtype,
        Self::ArraysMeetAtOneWidth,
        Self::BoundNeedsADtype,
        Self::ColumnPlaceIsInTheTable,
        Self::ConcatArrMeetsOneDtype,
        Self::ConditionPredicateIsBoolean,
        Self::DecimalScaleIsInRange,
        Self::DurationIsValid,
        Self::ElementDtypeIsImplemented,
        Self::ElementDtypeIsMeasured,
        Self::ElementOnlyInPivotAggregate,
        Self::EwmDecayIsValid,
        Self::EwmKeyMatchesTheValues,
        Self::ExplodeTakesAColumn,
        Self::ExplodeTakesListsAndArrays,
        Self::FieldIsOfTheStruct,
        Self::FieldNamesFitTheStruct,
        Self::FillNullLimitNeedsADirection,
        Self::FillNullTakesAValueOrAStrategy,
        Self::FilterPredicateIsBoolean,
        Self::FlatNumberIsNoList,
        Self::FoldedFunctionIsNoJoinKey,
        Self::FormatPlacesAreTheArguments,
        Self::GatherIndicesAreWholeNumbers,
        Self::GroupKeysDependOnTheTable,
        Self::GroupWindowReadsTheTable,
        Self::GroupedNamesAreDistinct,
        Self::HavingCastsToBoolean,
        Self::HavingGivesOneValue,
        Self::HolidaysAreAListOfDates,
        Self::IntegerBaseFitsThirtyTwoBits,
        Self::IsInTakesAList,
        Self::JoinKeyNamesAreNotRepeated,
        Self::JsonPathIsValid,
        Self::KeptOrderNeedsKeysOfTheRows,
        Self::KeyFlagsAreOneForEachKey,
        Self::KeyIsElementwise,
        Self::LiteralBesideValuesInAGroup,
        Self::LookupListIsTyped,
        Self::MomentIsNotShiftedInAnOpenNumber,
        Self::MomentsShareAZone,
        Self::NameKeepNeedsAColumn,
        Self::NanosecondMomentIsHeld,
        Self::NanosecondMomentHasAYear,
        Self::OneColumnIsNeeded,
        Self::OneOrZeroFitsTheDtype,
        Self::OpenNumberIsNotFloorDividedByANull,
        Self::OpenNumberIsNotReinterpreted,
        Self::OverlappingIsNotLeftmost,
        Self::ParameterTakesOneValue,
        Self::PatternIsValid,
        Self::PivotAggregateGivesOneValue,
        Self::PivotAggregateReadsNoColumn,
        Self::PlaceIsNotAStruct,
        Self::RangeIsValid,
        Self::ReinterpretTakesSignedOrADtype,
        Self::ReplacementListMeetsThePatterns,
        Self::ReplacementListsHoldNoNull,
        Self::ReplacementValuesMatchInNumber,
        Self::RollingKeyMatchesTheValues,
        Self::RollingMinSamplesFitsTheWindow,
        Self::RollingValuesAreNotAStruct,
        Self::SampleTakesNOrAFraction,
        Self::SeedIsUnsigned,
        Self::ShiftFillMeetsTheShiftedDtype,
        Self::StrptimeDtypeIsATime,
        Self::StructArithmeticNeedsNumbers,
        Self::StructIsFilledForwardOrBackward,
        Self::StructIsNoBoundOfALiteral,
        Self::StructKeyIsNotFilledWithANumber,
        Self::TimeFormatIsReadable,
        Self::TimeZoneIsValid,
        Self::ToStructNamesAreDistinct,
        Self::TypedListElementsFitTheirDtype,
        Self::TypedListIsGivenAListDtype,
        Self::TypedListMeetsOneDtype,
        Self::UniqueKeyIsNotABareValue,
        Self::UniqueKeysAreNotEmpty,
        Self::UnnestFieldsMeetNoColumn,
        Self::UnnestTakesStructs,
        Self::UnpivotNamesMeetNoColumn,
        Self::UnpivotValuesShareADtype,
        Self::ValuesMeetInCount,
        Self::WeekMaskHasABusinessDay,
        Self::WeekMaskIsSevenFlags,
        Self::WindowInputIsNotCounted,
        Self::WindowInputIsNotWidened,
        Self::WrittenNamesAreDistinct,
        Self::ZfillWidthFits,
    ];

    /// The name the tables give the rule.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ColumnPlaceIsInTheTable => "column-place-is-in-the-table",
            Self::OneOrZeroFitsTheDtype => "one-or-zero-fits-the-dtype",
            Self::PivotAggregateReadsNoColumn => "pivot-aggregate-reads-no-column",
            Self::PivotAggregateGivesOneValue => "pivot-aggregate-gives-one-value",
            Self::ConditionPredicateIsBoolean => "condition-predicate-is-boolean",
            Self::DecimalScaleIsInRange => "decimal-scale-is-in-range",
            Self::DurationIsValid => "duration-is-valid",
            Self::ElementDtypeIsImplemented => "element-dtype-is-implemented",
            Self::ElementDtypeIsMeasured => "element-dtype-is-measured",
            Self::AliasIsNoJoinKey => "alias-is-no-join-key",
            Self::NameKeepNeedsAColumn => "name-keep-needs-a-column",
            Self::AngleIsNotOfAStruct => "angle-is-not-of-a-struct",
            Self::AppendWithoutUpcastMeetsOneDtype => "append-without-upcast-meets-one-dtype",
            Self::ConcatArrMeetsOneDtype => "concat-arr-meets-one-dtype",
            Self::FormatPlacesAreTheArguments => "format-places-are-the-arguments",
            Self::ArrayCutIsOfAConstant => "array-cut-is-of-a-constant",
            Self::ArrayPlaceIsInTheWidth => "array-place-is-in-the-width",
            Self::ArrayCutKeepsItsDtype => "array-cut-keeps-its-dtype",
            Self::PlaceIsNotAStruct => "place-is-not-a-struct",
            Self::ArraysMeetAtOneWidth => "arrays-meet-at-one-width",
            Self::BoundNeedsADtype => "bound-needs-a-dtype",
            Self::ElementOnlyInPivotAggregate => "element-only-in-pivot-aggregate",
            Self::EwmDecayIsValid => "ewm-decay-is-valid",
            Self::EwmKeyMatchesTheValues => "ewm-key-matches-the-values",
            Self::FieldIsOfTheStruct => "field-is-of-the-struct",
            Self::FieldNamesFitTheStruct => "field-names-fit-the-struct",
            Self::FillNullLimitNeedsADirection => "fill-null-limit-needs-a-direction",
            Self::FillNullTakesAValueOrAStrategy => "fill-null-takes-a-value-or-a-strategy",
            Self::FilterPredicateIsBoolean => "filter-predicate-is-boolean",
            Self::FlatNumberIsNoList => "flat-number-is-no-list",
            Self::FoldedFunctionIsNoJoinKey => "folded-function-is-no-join-key",
            Self::GatherIndicesAreWholeNumbers => "gather-indices-are-whole-numbers",
            Self::GroupKeysDependOnTheTable => "group-keys-depend-on-the-table",
            Self::GroupWindowReadsTheTable => "group-window-reads-the-table",
            Self::GroupedNamesAreDistinct => "grouped-names-are-distinct",
            Self::HavingCastsToBoolean => "having-casts-to-boolean",
            Self::HavingGivesOneValue => "having-gives-one-value",
            Self::HolidaysAreAListOfDates => "holidays-are-a-list-of-dates",
            Self::IntegerBaseFitsThirtyTwoBits => "integer-base-fits-thirty-two-bits",
            Self::JsonPathIsValid => "json-path-is-valid",
            Self::IsInTakesAList => "is-in-takes-a-list",
            Self::JoinKeyNamesAreNotRepeated => "join-key-names-are-not-repeated",
            Self::KeptOrderNeedsKeysOfTheRows => "kept-order-needs-keys-of-the-rows",
            Self::KeyFlagsAreOneForEachKey => "key-flags-are-one-for-each-key",
            Self::KeyIsElementwise => "key-is-elementwise",
            Self::LiteralBesideValuesInAGroup => "literal-beside-values-in-a-group",
            Self::LookupListIsTyped => "lookup-list-is-typed",
            Self::MomentsShareAZone => "moments-share-a-zone",
            Self::NanosecondMomentIsHeld => "nanosecond-moment-is-held",
            Self::NanosecondMomentHasAYear => "nanosecond-moment-has-a-year",
            Self::OneColumnIsNeeded => "one-column-is-needed",
            Self::ParameterTakesOneValue => "parameter-takes-one-value",
            Self::PatternIsValid => "pattern-is-valid",
            Self::RangeIsValid => "range-is-valid",
            Self::OverlappingIsNotLeftmost => "overlapping-is-not-leftmost",
            Self::ReplacementListMeetsThePatterns => "replacement-list-meets-the-patterns",
            Self::ReplacementListsHoldNoNull => "replacement-lists-hold-no-null",
            Self::ReplacementValuesMatchInNumber => "replacement-values-match-in-number",
            Self::RollingKeyMatchesTheValues => "rolling-key-matches-the-values",
            Self::RollingMinSamplesFitsTheWindow => "rolling-min-samples-fits-the-window",
            Self::RollingValuesAreNotAStruct => "rolling-values-are-not-a-struct",
            Self::SampleTakesNOrAFraction => "sample-takes-n-or-a-fraction",
            Self::SeedIsUnsigned => "seed-is-unsigned",
            Self::ShiftFillMeetsTheShiftedDtype => "shift-fill-meets-the-shifted-dtype",
            Self::StrptimeDtypeIsATime => "strptime-dtype-is-a-time",
            Self::StructArithmeticNeedsNumbers => "struct-arithmetic-needs-numbers",
            Self::StructIsFilledForwardOrBackward => "struct-is-filled-forward-or-backward",
            Self::TimeFormatIsReadable => "time-format-is-readable",
            Self::TimeZoneIsValid => "time-zone-is-valid",
            Self::ToStructNamesAreDistinct => "to-struct-names-are-distinct",
            Self::TypedListElementsFitTheirDtype => "typed-list-elements-fit-their-dtype",
            Self::TypedListIsGivenAListDtype => "typed-list-is-given-a-list-dtype",
            Self::TypedListMeetsOneDtype => "typed-list-meets-one-dtype",
            Self::UniqueKeyIsNotABareValue => "unique-key-is-not-a-bare-value",
            Self::UniqueKeysAreNotEmpty => "unique-keys-are-not-empty",
            Self::UnnestFieldsMeetNoColumn => "unnest-fields-meet-no-column",
            Self::UnnestTakesStructs => "unnest-takes-structs",
            Self::UnpivotNamesMeetNoColumn => "unpivot-names-meet-no-column",
            Self::ExplodeTakesListsAndArrays => "explode-takes-lists-and-arrays",
            Self::ExplodeTakesAColumn => "explode-takes-a-column",
            Self::UnpivotValuesShareADtype => "unpivot-values-share-a-dtype",
            Self::ValuesMeetInCount => "values-meet-in-count",
            Self::WeekMaskHasABusinessDay => "week-mask-has-a-business-day",
            Self::WeekMaskIsSevenFlags => "week-mask-is-seven-flags",
            Self::WindowInputIsNotCounted => "window-input-is-not-counted",
            Self::WindowInputIsNotWidened => "window-input-is-not-widened",
            Self::WrittenNamesAreDistinct => "written-names-are-distinct",
            Self::ZfillWidthFits => "zfill-width-fits",
            Self::StructKeyIsNotFilledWithANumber => "struct-key-is-not-filled-with-a-number",
            Self::StructIsNoBoundOfALiteral => "struct-is-no-bound-of-a-literal",
            Self::MomentIsNotShiftedInAnOpenNumber => "moment-is-not-shifted-in-an-open-number",
            Self::OpenNumberIsNotFloorDividedByANull => {
                "open-number-is-not-floor-divided-by-a-null"
            }
            Self::ReinterpretTakesSignedOrADtype => "reinterpret-takes-signed-or-a-dtype",
            Self::OpenNumberIsNotReinterpreted => "open-number-is-not-reinterpreted",
        }
    }

    /// The rule named `name` in a table.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.name() == name)
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}
