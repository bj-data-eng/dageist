//! Diagnostic identities and reasons shared across engine boundaries.

use std::fmt;

/// Who refused an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalSource {
    /// Polars, as the tables recorded it, at this stage.
    Polars(Stage),
    /// A rule Polars does not hold.
    Rule(Rule),
    /// The structure of an expression: a step is not part of one, a method
    /// needs an expression before it, a `then` or an `otherwise` needs its
    /// `when`.
    Structure,
}

/// Why an entry is not valid at a location.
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
    /// At schema resolution, when it built the query plan, before any data.
    SchemaResolution,
    /// At execution on a few rows, though schema resolution accepted
    /// it. This is an error the schema alone does not show.
    Execution,
    /// At execution on a table with no rows, though execution on rows succeeded.
    EmptyExecution,
}

impl Stage {
    /// Every stage, in the order Polars meets them.
    pub const ALL: [Self; 3] = [
        Self::SchemaResolution,
        Self::Execution,
        Self::EmptyExecution,
    ];

    /// The word the tables use.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SchemaResolution => "schema",
            Self::Execution => "rows",
            Self::EmptyExecution => "empty",
        }
    }
}

/// A rule that holds wherever it applies, whatever Polars does.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// A pivot's aggregate gives one value per group. Polars lets a running sum stand there.
    PivotAggregateGivesOneValue,
    /// A `having`'s predicate gives one value per group, as an aggregation that gives no
    /// `List` does: an expression that gives the values of the group is a `List` that Polars cannot
    /// cast to a `Boolean` at execution.
    HavingGivesOneValue,
    /// A `having`'s predicate is a value Polars casts to a `Boolean` to keep a group or not where
    /// it is the whole predicate: a `Boolean`, a numeric value, or null. A `String`, a `Date`, a
    /// `List`, a `Struct` and the other dtypes it refuses at execution, and beside another
    /// predicate, which Polars combines it with as it combines a filter's predicates, it must
    /// be a `Boolean`.
    HavingCastsToBoolean,
    /// The columns a group by gives have distinct names: its keys, its aggregations and, in a
    /// window grouping, the index column and the bounds of its windows, each named by the column
    /// its expression reads or by the name it is given, and Polars refuses a name given twice.
    GroupedNamesAreDistinct,
    /// A filter's only predicate is one column: an expression that gives several, as the unnest of
    /// a `Struct` of several fields does, or zero, as the unnest of a `Struct` of no field does, is
    /// refused there, and accepted beside another predicate.
    OneColumnIsNeeded,
    /// The columns that the expressions of a `select` or of `with_columns` write have distinct
    /// names, the columns that an unnest and `struct.field` write being named by their fields.
    WrittenNamesAreDistinct,
    /// The predicate of a condition is a `Boolean`. Polars finds an integer there only at
    /// execution.
    ConditionPredicateIsBoolean,
    /// The predicate of a `filter` is a `Boolean`, and so is what a condition in it gives. Polars
    /// refuses an expression that ends in anything else, but a method whose result is not a
    /// `Boolean` may stand partway through one.
    FilterPredicateIsBoolean,
    /// `polars.element` is valid only in a body: the `aggregate_function` of `pivot`, the `expr` of
    /// `list.eval`, `list.agg`, `arr.eval`, `arr.agg` and `cumulative_eval` and the `predicate` of
    /// `list.filter`.
    /// Polars refuses it elsewhere, or panics.
    ElementOnlyInABody,
    /// The body of `list.agg`, of `arr.agg`, of `arr.eval` with `as_list` and of `cumulative_eval`
    /// with `min_samples=0` is not a constant. Polars evaluates a scalar elementwise body that
    /// reads no column once for each element and not once for each sub-list or sub-array. For
    /// `list.agg`, in a group or a window, it then reads memory that nothing wrote. For an array
    /// method it panics where an array is not null. For `cumulative_eval` it gives one value of a
    /// body that reads nothing of the prefix, an aggregation of a literal among them, for the whole
    /// column, and in a group or a window it can read past the end of a buffer. With
    /// `min_samples >= 1` it is right.
    /// The rule also refuses a few bodies of the array methods that Polars evaluates for each
    /// sub-array, such as `len() >= 0`, which the judge takes for constant as for a list.
    ///
    /// Two checks hold the rule. The walk, and the engine as it starts a build, judge the body as
    /// written, which gives the place of the call. That judge takes for constant what Polars may
    /// rewrite to a literal: a part beside a selector that leaves no column, `lower_bound`,
    /// `upper_bound`, a comparison of a scalar with a null or with a literal that Polars does not
    /// hold as written, a comparison of a count that no count can fail, an `is_between` of a
    /// count or after a value that does not vary, and `eq_missing` and `ne_missing` with a literal
    /// that some dtype does not hold. It is stricter than Polars where the structure does not
    /// tell, as for `lit(1).sort()` and a comparison of an aggregation with a connected value. It
    /// cannot follow each rewrite, so the engine also checks the plan of each built step, as
    /// Polars converts it and as Polars optimizes it, which carries the memory safety.
    AggregatedBodyIsNoConstant,
    /// The predicate of `list.filter` is a `Boolean`. Polars finds another dtype only at
    /// execution, on a table with rows; the rule refuses it on each table.
    ListFilterPredicateIsBoolean,
    /// The body of a method of the `list` or the `arr` namespace, and of `cumulative_eval`, gives
    /// one column, as a selection of one column and a read of one field do. Polars refuses a body
    /// that gives two columns of one name, and takes a selection of no column by leaving out the
    /// call.
    BodyGivesOneColumn,
    /// Without `as_list`, the body of `arr.eval` has the planned height of a column, which
    /// `aexpr_projection_height` in `polars-plan` derives from its calls and not from the number of
    /// values. Polars refuses another body at schema resolution, such as a sum, a literal, a slice
    /// or a `filter`, even where it keeps one value for each element, as `element().head(3)` for a
    /// width of 3 does.
    ArrayEvalBodyIsLengthPreserving,
    /// Where a body of a method of the `list` or the `arr` namespace reads a column of the table,
    /// it reads the value of the row, so the value the call follows has one value for each row.
    /// A constraint of a condition reads the column that it names. In `agg`, `having` and
    /// `over`, the walk takes an expression that starts from a column, from a function of which
    /// an argument reads a column row by row, or from a condition of which a predicate, a
    /// constraint or a value does, and `pl.lit` or a connected value followed by nothing but
    /// casts, aliases and the `name` methods that rename. It refuses an aggregation, a count of
    /// values and every other expression. This is stricter than Polars, which keeps more values
    /// as literals. The walk also refuses two conditions that read a column row by row: one
    /// that does so in its constraints alone, and in `over` one whose values are one expression
    /// that reads none (#671). The walk does not count the values of some functions, such as
    /// `coalesce` and `struct`, that are given a counted value, and takes them for one value
    /// for each row (#673). Elsewhere Polars broadcasts one value to the rows and refuses
    /// another count. A table with no rows takes a count of none or of several, which the rule
    /// refuses as well. Where the data decide whether there is one value, the step is left to
    /// Polars. This is about the outermost body: in a body in a body, the column already has
    /// the value of the row.
    ColumnInABodyMeetsTheRows,
    /// `rolling` stands in no body over the elements of a sub-list, sub-array or prefix.
    /// Polars refuses an index that is a column of the table where the body runs. It takes the
    /// index `""`, which is the element, and the rule refuses that too: the `rolling_*` methods
    /// give the windows of the elements.
    RollingStandsInNoElementBody,
    /// In a body, the first expression of `arg_sort_by` ends with an `alias` or is one column of
    /// its name with no call after it. Polars takes the name of the result from that expression,
    /// and panics as the expression is built where it finds none, as for the element and a
    /// selection by index. The rule is stricter than Polars, which also takes a name from other
    /// expressions, such as a literal, a column with a call after it and some arguments.
    ArgSortByNamesItsFirstKey,
    /// An exponentially weighted method over the rows is given exactly one of `com`, `span`,
    /// `half_life` and `alpha`, in its range: Python refuses zero given, more than one and a value
    /// outside the range of the parameter given before Polars is asked, whatever the values.
    EwmDecayIsValid,
    /// A `Datetime` or a `Duration` built from numeric literals is no part of a join's key or of a
    /// predicate of `join_where`:
    /// Polars folds the call into a literal and names it by an alias, which a key may not hold
    /// anywhere: Polars refuses the key with `'alias' is not allowed in a join key`. A column among
    /// the parts, or a zone, leaves the call a call. The values may stop the folding, as a month of
    /// 13 does, and Polars then refuses the call at execution, in the in-memory and the streaming
    /// engine.
    FoldedFunctionIsNoJoinKey,
    /// The index of `struct[index]` is one of the `Struct`'s: from `-n` to `n - 1` for a `Struct`
    /// of `n` fields. Polars refuses another at schema resolution, `cannot get the i-th column
    /// when schema has n columns`, whatever the rows, in the in-memory and the streaming
    /// engine.
    FieldIndexIsInTheStruct,
    /// A field that a method reads or drops is one of the fields of the `Struct` it is applied to,
    /// which the walk knows: Polars refuses a name that is no field of it, or one that was renamed
    /// or dropped before.
    FieldIsOfTheStruct,
    /// The names given to the fields of a `Struct` are as many as its fields where it is renamed,
    /// or as the width of the `Array` it is made of, and no two fields of a `Struct` have the same
    /// name.
    FieldNamesFitTheStruct,
    /// No two names given to the fields of a `Struct` that a `List` or an `Array` is made into are
    /// the same. This is stricter than Polars by design, and the rule can go once a release of
    /// Polars refuses these names itself.
    ///
    /// Polars 2.2.0 accepts them, though `polars.struct` and `struct.rename_fields` refuse the same
    /// names, and the `Struct` it builds is inconsistent: its dtype and its `Series` hold two
    /// fields of one name, `struct.field` reads the first and a row's value holds both,
    /// `struct.unnest` is refused at execution after schema resolution accepted it (the Python
    /// binding keeps the first), and `clear`, `pl.concat` and a streaming query panic. The open
    /// pull request pola-rs/polars#30725, "Make struct dtypes valid by construction", makes the
    /// dtype refuse duplicate names. The test
    /// `polars_accepts_a_list_made_a_struct_of_a_name_given_twice_and_builds_one_that_disagrees_with_itself`
    /// shows it on the vendored Polars.
    ToStructNamesAreDistinct,
    /// A list literal is given a `List` dtype or no dtype: Python builds it as the one value of a
    /// `Series` of that dtype, and refuses the dtype of a scalar, an integer or a `String` dtype,
    /// given to it, before it asks Polars, whatever the elements, whether the table has rows or
    /// not.
    TypedListIsGivenAListDtype,
    /// The elements of a list literal given a `List` dtype each fit its inner dtype: Python's
    /// constructor refuses a float given to an integer dtype, a string given to a numeric or a
    /// `Boolean` dtype and an integer or a Boolean given to `String`, whatever the value, whether
    /// the table has rows or not. A value of a dtype the inner dtype accepts, one out of range for
    /// it or a string that is no valid `Datetime`, is for the value to decide. A string given to a
    /// `Duration` is refused too, which is stricter than Python, where it is cast to a null,
    /// silently.
    TypedListElementsFitTheirDtype,
    /// The elements of a list literal without an explicit dtype have one dtype: Python infers
    /// the list's dtype from its first element that is not null and refuses a later one it cannot
    /// cast to that dtype, a string beside numeric values, a float before an integer that follows a
    /// null, any other dtype beside a null, whatever the values, whether the table has rows or not.
    TypedListMeetsOneDtype,
    /// A join pairs no two output column names twice: the keys of each side
    /// are named by the column they read, and a key that repeats the name of
    /// an earlier one, beside a key on the other side that repeats the name it
    /// was paired with, makes the same pair again.
    JoinKeyNamesAreNotRepeated,
    /// A predicate of `join_where` is elementwise, or a scalar literal: Polars' own analysis of the
    /// expression, over the columns of both tables, says it is row separable and gives a value for
    /// each row or one scalar. Polars accepts other predicates, such as an aggregation or a window,
    /// whose rows can depend on `how`, on whether its engine is the in-memory or the streaming
    /// engine, and on the number of threads. Where Polars cannot resolve the expression, the rule
    /// says nothing and Polars gives its own refusal. The engine asks as it builds the step.
    JoinWherePredicateIsElementwise,
    /// A predicate of `join_where` selects no columns: Polars resolves a predicate without
    /// expanding it, so it refuses a selection, also of one column, such as `first()`, `nth`, a
    /// pattern, `col` of several names, `exclude`, `struct.unnest` and a field of a struct by its
    /// index, with "not allowed in this context/location", whatever the rows, in the in-memory and
    /// the streaming engine.
    JoinWherePredicateIsNoSelection,
    /// `join_where` is given at least one predicate: Polars refuses a call with none, with
    /// "expected join keys/predicates", whatever the rows, in the in-memory and the streaming
    /// engine.
    JoinWhereTakesAPredicate,
    /// `struct.json_encode` is not applied to a value that holds `Binary` at any depth: a
    /// `Binary`, a field, or the inner dtype of a `List`, an `Array`, a `Map` or an extension.
    /// Polars writes no `Binary` to JSON and panics at execution, in the in-memory and the
    /// streaming engine, of a table with no rows too in a `select`. Where it evaluates no value,
    /// as its streaming engine does in `agg` of a table with no rows, it does not panic. A value
    /// whose dtype the walk cannot tell, and whose planned dtype does not show its `Binary`, is not
    /// refused, such as a `coalesce` with a condition of a `Date` and an integer literal without a
    /// dtype (#227).
    JsonEncodeTakesNoBinary,
    /// A duration literal, where a method parses a string as a duration, is a duration string
    /// Polars parses.
    DurationIsValid,
    /// A method of the `list` or the `arr` namespace is applied to an inner dtype that Polars
    /// implements it for: for the others it panics at execution.
    ElementDtypeIsImplemented,
    /// A method whose result depends on the inner dtype of a `List` or an `Array` is applied to
    /// one the tables are measured for: for another Polars is not asked, and may panic.
    ElementDtypeIsMeasured,
    /// A value that is cast is cast to a dtype that Polars gives of it: the value that `cast`
    /// follows, `new` and `default` of `replace_strict` with a `return_dtype`, and `value` of
    /// `repeat` with a `dtype`. Polars keeps the values of a cast to a `List` of `Null`, gives
    /// `UInt8` values where `Binary` is cast to a `List` of `Enum`, and casts the fields of a
    /// `Struct` one by one, so it refuses the cast or gives values of another dtype than it plans,
    /// in the in-memory and the streaming engine. Where it streams and reads the planned dtype, it
    /// panics.
    CastGivesTheNamedDtype,
    /// A step with a part that the walk did not judge runs where the dtype of each value that a
    /// call follows or is given was looked up: no rule is asked of a value whose dtype was not, as
    /// one of a part that Polars refuses apart from the step. A run alone gives it.
    DtypeOfEachValueIsRead,
    /// A `List` or an `Array` of `Struct` is combined with `Struct` values of the same fields.
    /// The tables measured a `Struct` of one set of fields on both sides of a call, so a run of
    /// a step with a part that the walk did not judge refuses, in any part of that step, a call of
    /// a method that depends on the inner dtype, of a method of `list` or `arr`, of `is_in` or of
    /// a function that puts its expressions in one dtype that puts such a value beside a `Struct`
    /// of other fields, and a function of several expressions or `list.concat` that puts it beside
    /// a value that holds no `Struct`, other than a null or, beside one value, a `String`. Polars
    /// errs on some of what is refused, panics on some, as on a concat of a `List` of `Struct`, a
    /// `String` and a `Binary`, gives another dtype than it plans for some, and computes some, as
    /// a `coalesce` with a `List` of `String`. A `shift` with such a `fill_value` is not among
    /// them (#889).
    NestedStructsShareFields,
    /// `arctan2` is not given a `Struct`, as the `y` or as the `x`: Polars casts the `y` to a
    /// numeric dtype and overflows its stack where a row of a `Struct` holds a value, which ends
    /// the process in the in-memory and the streaming engine, and panics where it unwraps the cast
    /// of a `Struct` given as the `x`. A table with no rows, and a `Struct` that is null in every
    /// row, give no error.
    AngleIsNotOfAStruct,
    /// An `append` with `upcast=False` is given the dtype of the expression it is applied to:
    /// Polars appends two columns of one dtype and refuses two that differ, a numeric literal
    /// without an explicit dtype among them.
    AppendWithoutUpcastMeetsOneDtype,
    /// The expressions that `concat_arr` concatenates into an `Array` are of one dtype, to the time
    /// unit, the time zone and the precision, as Polars resolves their dtypes at schema resolution:
    /// the widths of the arrays among them may differ, and the result is as wide as all of them
    /// together.
    ConcatArrMeetsOneDtype,
    /// The format string of `format` holds one `{}` placeholder for each expression it is given and
    /// no other placeholder, with a literal brace written by doubling it: Polars refuses a
    /// placeholder without an expression, an expression without a placeholder and an unmatched
    /// brace, when the call is built.
    FormatPlacesAreTheArguments,
    /// The offset and the length of `arr.head`, `arr.tail` and `arr.slice` with `as_array` set are
    /// constant integers: Polars reads them from the expressions as they are written, refuses a
    /// column, a float literal without an integer dtype, a string or a null when it builds the
    /// expression, saying that the offset or the length must be a constant integer, and panics
    /// where one applies another operator, as a sum or a product of literals does, or is a
    /// difference beyond the integer range.
    ArrayCutIsOfAConstant,
    /// An integer literal index that `arr.get` reads of the `Array` in each row, without
    /// `null_on_oob`, is within the width of the `Array`: Polars refuses an index out of
    /// bounds, as `get(3)` and `get(-4)` of arrays of width 3, at schema resolution.
    ArrayPlaceIsInTheWidth,
    /// `arr.head`, `arr.tail` and `arr.slice` of an `Array` whose inner dtype is or holds, at any
    /// depth, a dtype that Polars stores as another dtype (`Date`, `Datetime`, `Duration`, `Time`,
    /// `Decimal`, `Categorical`, `Enum`, `Map` or an extension dtype) do not set `as_array`: Polars
    /// gives the `Array` it builds that inner dtype at schema resolution, and at execution the
    /// dtype the values are stored as. Temporary, until Polars keeps the inner dtype (#831).
    ArrayCutKeepsItsDtype,
    /// The linear `interpolate`, which a call with no `method` and `LazyFrame.interpolate` run,
    /// does not take an `Array` whose inner dtype is or holds, at any depth, a dtype that Polars
    /// stores as another dtype (`Date`, `Datetime`, `Duration`, `Time`, `Decimal`, `Categorical`,
    /// `Enum`, `Map` or an extension dtype): Polars gives the values as they are stored under the
    /// dtype of its schema. Its in-memory engine gives them with no error, and its streaming
    /// engine panics where the column holds a null. Temporary, until Polars keeps the dtype (#846).
    ArrayInterpolateKeepsItsDtype,
    /// The index that `get` reads of each `List` or `Array` is an integer, the dtype Polars
    /// casts what it is given to: a `Struct` is the one dtype it panics on, at execution, by an
    /// unwrap of the cast that failed.
    PlaceIsNotAStruct,
    /// `Array` operands that give an `Array` are of one width, which is known: Polars refuses
    /// arithmetic on arrays of two widths, and their `arr.dot`, at schema resolution; it refuses to
    /// concatenate them into a `List` only at execution, and accepts them on a table with no rows.
    /// It gives a `List` where it fills one with the other.
    ArraysMeetAtOneWidth,
    /// `bin_intervals` is given a count or a list of breakpoints, `bin_quantiles` a count, a float
    /// or a list of fractions, and `bin_ranks` a count or a list of fractions. The fractions are
    /// numeric, `0 <= q <= 1`, and do not decrease, as Polars refuses them when the expression is
    /// built. A Boolean is refused as a count and among the fractions of `bin_quantiles` and of
    /// `bin_ranks`, which is stricter than Python. Python takes a count of `True` as 1. It takes a
    /// Boolean among the fractions as 0 or 1, in any list of `bin_ranks` and in a list of
    /// `bin_quantiles` that also holds a number; it refuses a list of `bin_quantiles` of Booleans
    /// alone.
    BinArgumentIsValid,
    /// The breakpoints of `bin_intervals` given as a list make one `Series`, of the dtype of the
    /// first of them, which is cast to the dtype of the column, or with the column to their
    /// supertype where both are numeric. The cast list holds no null, no value that the dtype does
    /// not hold, and no value smaller than the one before it. Polars refuses the other lists at
    /// schema resolution, whatever the rows, in the in-memory and the streaming engine. No
    /// `Decimal` of `s` places holds an integer of a magnitude of `10^(38 - s)` or more. Where the
    /// walk cannot tell the dtype of the column, its categories or the values as that dtype holds
    /// them, it leaves the list to Polars.
    BinBreaksAreValid,
    /// A count of bins is `1 <= n <= 100000`. Polars refuses zero bins when the expression is
    /// built, and allocates a breakpoint for each bin of a count before it reads the column.
    BinCountIsWithinBounds,
    /// `bin_intervals` given a count takes a numeric column, as it takes the least and the
    /// greatest of its values: Polars refuses another dtype at schema resolution.
    BinCountTakesNumeric,
    /// `labels` of the binning methods is `False`, which gives the index of each bin, or a list of
    /// strings that differ, one for each bin: one more than the breakpoints or the fractions, or
    /// as many as the count. Polars refuses the other lists at schema resolution. A string, which
    /// Python takes as a list of its characters, is refused too.
    BinLabelsAreOneForEachBin,
    /// The minimum and the maximum of a dtype, `lower_bound` and `upper_bound`, are not applied to
    /// a numeric literal without an explicit dtype, or to an expression that keeps it dynamic:
    /// Polars has no bound of the dynamic dtype `dyn int` or `dyn float`, and refuses it at schema
    /// resolution, whatever the values, in the in-memory and the streaming engine, whether the
    /// table has rows or not. Give the literal a dtype, or use a column.
    BoundNeedsADtype,
    /// `cat.len_bytes`, `len_chars`, `starts_with`, `ends_with` and `slice` take a `Categorical`
    /// or an `Enum`: Polars resolves their schema for any dtype and panics at execution on another,
    /// with rows or none, in the in-memory and the streaming engine.
    CatMethodTakesCategories,
    /// The `dtype` of `cat.to` is a `Categorical` or an `Enum`: Polars refuses any other.
    CatToTakesCategories,
    /// `cat.to` takes no `String` and no `Struct`, neither of which holds codes. Polars takes a
    /// `String` as codes all the same, so that a string that is no number becomes a null with no
    /// error, and the engine is stricter there. It panics where it reads the codes of a `Struct`,
    /// with rows, in the in-memory and the streaming engine.
    CatToTakesCodes,
    /// Where `maintain_order` keeps the order of the groups, a key of a group by is a scalar or
    /// gives as many values as the table has rows. Polars refuses a key that keeps some of the
    /// values, as `first` or `drop_nulls` does, for lengths that differ.
    KeptOrderNeedsKeysOfTheRows,
    /// A group by that goes on to count its groups has a key that depends on the table, or keys
    /// that are all scalars. A key depends on the table where it reads a column, selects columns,
    /// takes the table's length, is a window function over the table's rows or a rolling window, or
    /// takes a field of a `Struct` that no expression of its own makes. Where no key depends on the
    /// table and one is not a scalar, as a range, a repeat, a `linear_space`, a connected list, the
    /// `head`, the `tail`, the slice or the unique values of a literal, a literal clipped or tested
    /// between bounds where a range is a bound, the condition of a range or the unnested
    /// `value_counts` of a literal are not, and every aggregation reads no column either, as the
    /// count of the groups does, Polars' streaming engine sizes the groups from a column of the
    /// table it has pruned to no column, and panics. A literal, the sum or the largest of values,
    /// and the elementwise methods, casts and string methods of a literal are scalars. The engine
    /// does not look into the body of an `eval`, and in the body of a struct evaluation it looks
    /// for a column or the length. It asks Polars' own analysis of each key against the table the
    /// step reads where it builds the group by, and a key Polars cannot resolve is not a scalar, so
    /// the refusal is the engine's, given before Polars is asked, and the walk guesses nothing of
    /// it. A literal in a window over a literal depends on the table as Polars reads it, and the
    /// rule leaves it to Polars.
    GroupKeysDependOnTheTable,
    /// A window function is in the keys or the aggregations of a group by whose keys and
    /// aggregations read no column of the table. Polars' streaming engine plans such a group by
    /// from a table it has pruned to no column, and a window it plans there is given the rows of no
    /// column to size it by: where an aggregation holds the window and the keys make more groups
    /// than the table has rows, it reads out of bounds and ends its process, and where a key is the
    /// window, the keys it gives are values it never wrote, and Polars gives no error. The engine
    /// asks Polars' own analysis of the keys, the conditions and the aggregations against the table
    /// the step reads, and the refusal is the engine's, given before Polars is asked. It builds the
    /// group by before it knows the rows of the table, so the refusal applies whatever the count of
    /// groups is, stricter by design where the keys make as many groups as the table has rows or
    /// fewer. The check reads `polars.len` as a read of the rows of the table, so a group by whose
    /// aggregations are `polars.len` and a window is left to Polars, which ends its process on one
    /// over a table of no rows; no grid asks it.
    GroupWindowReadsTheTable,
    /// The Boolean parameters a call takes for each key, `reverse` of `top_k_by`, `bottom_k_by` and
    /// the steps `top_k` and `bottom_k`, and `descending` and `nulls_last` of `arg_sort_by`,
    /// `sort_by` and the steps `sort` and `set_sorted`, are one Boolean, which applies to every
    /// key, or a list with one Boolean for each key, each `True` or `False`: Python's `extend_bool`
    /// refuses a list of another length, `the length of `reverse` (1) does not match the length of
    /// `by` (2)`, and its binding a `None` in the list, `'None' is not an instance of 'bool'`,
    /// before it asks Polars, whatever the rows, in the in-memory and the streaming engine, whether
    /// the table has rows or not. The keys of `set_sorted` are its columns, and its binding, which
    /// refuses with words of its own, also takes a list of one Boolean for any count of columns.
    KeyFlagsAreOneForEachKey,
    /// A join's own key, and the key of a window in what a group by evaluates in `agg` or `having`
    /// (what the window groups by, and what it orders by), is elementwise: it holds no
    /// `Expr.rolling`, no aggregation beside a column, no column compared with a null, no
    /// comparison of missing values of an integer column with a float literal or an integer
    /// literal its dtype cannot hold, as Polars reads the literal, and no replacement of values
    /// that are not literals.
    KeyIsElementwise,
    /// The `by` key of `ewm_mean_by`, `ewm_sum_by` and `interpolate_by` is as long as the
    /// expression the method is applied to: Polars refuses a key of one value beside many values,
    /// of many beside one, and of another length beside any, in the in-memory and the streaming
    /// engine, whether the table has rows or not.
    KeyMatchesTheValues,
    /// In a group by's `agg` or `having`, a method gets no group values beside a literal that it
    /// maps or whose values it replaces. Such a method also gets no scalar that an aggregation
    /// gave, if it replaces or stands in a `having`. Polars cannot replace a literal by values for
    /// each row, and refuses a map of one value beside many as of another length.
    LiteralBesideValuesInAGroup,
    /// An expression of literals alone, or one that reads an integer other than an `Int32`, is not
    /// looked up with `is_in` in a list built from numeric literals without an explicit dtype, as a
    /// `repeat` of one is, or what the calls that keep its dtype dynamic make of it, nor in what
    /// the calls that keep a list make of such a list: Polars builds the set it looks an expression
    /// of literals up in as a `Series` of the dynamic dtype, which it cannot build, and panics. The
    /// dynamic literals fall back to `Int32`, beside which another integer dtype is refused, or
    /// panics where a group by or a window function evaluates it in the in-memory engine. Give the
    /// literals a dtype, or cast the column to `Int32`.
    LookupListIsTyped,
    /// A parameter that Polars reads as a scalar is given a scalar: not the rows, not a count of
    /// values that the data or the arguments decide, and, for the `n` of `shift` and `diff` and the
    /// `fill_value` of `shift`, not a scalar that a method took from a scalar.
    ParameterTakesOneValue,
    /// A pattern is a regular expression Polars can compile, unless a parameter such as
    /// `literal` makes it a literal string.
    PatternIsValid,
    /// A range or a repeat given as literals is one Polars can build and slice: a non-zero step, an
    /// interval of the time unit its bounds are in, bounds the dtype holds, a count `n >= 0` and,
    /// of it, no negative length to slice any value, the bytes of a binary value or the string of a
    /// category by; the `n` of
    /// `extend_constant`, an integer `n >= 0`; the `by` of `repeat_by`, a value that a `UInt32`
    /// holds or a null; and the `bin_count` of `hist`, an integer that a `UInt32` holds.
    RangeIsValid,
    /// A replacement is given as many new values as old ones, or one, and a strict one a
    /// default of as many values as what it follows, or one. Polars refuses `new` of many values
    /// beside an `old` of one, and a `default` of many beside a value of one, at execution.
    ReplacementValuesMatchInNumber,
    /// The `dimensions` of `reshape` hold at least one dimension, no negative one after the first,
    /// and no leading part that multiplies past 4,294,967,295, the limit of a range and the most
    /// values a column of Polars holds. Polars panics on no dimension as it resolves the schema and
    /// refuses a negative one after the first there, and multiplies the dimensions unchecked, so
    /// that a product past what its index holds wraps in a release build, where it can panic as
    /// the arrays are made, and panics in a debug build. A negative first dimension is inferred,
    /// `-2` as `-1`. Stricter than Polars on a column of no value, which it gives no rows in a
    /// shape such as `(-1, 65536, 65536)` or `(-1, 4294967296)`.
    ReshapeDimensionsAreValid,
    /// The `by` key of a rolling method over a time-based window is as long as the expression the
    /// method is applied to: where that holds values, Polars refuses a key of one value beside
    /// many values, of many beside one, and of zero beside any, in the in-memory and the
    /// streaming engine, whether the table has rows or not; where it holds none, as on a table
    /// with no rows or after a filter that keeps no row, it accepts a key of any length, which it
    /// does not read.
    RollingKeyMatchesTheValues,
    /// The values a window must hold for it to give one are no more than the window's own: Polars
    /// refuses a `min_samples` above the `window_size` for the sum, the minimum, the maximum, the
    /// mean, the median, the standard deviation, the variance, a quantile and a rank, whatever the
    /// values, in its in-memory engine, and in its streaming engine where the expression the window
    /// is applied to holds values; where it holds none, as on a table with no rows or after a
    /// filter that keeps no row, its streaming engine gives an empty result. It gives null for the
    /// skew and the kurtosis.
    RollingMinSamplesFitsTheWindow,
    /// The mean, the median, a quantile, the standard deviation and the variance of the values in a
    /// window are not applied to a `Struct`: Polars casts the `Struct` to a numeric dtype field by
    /// field and panics at execution, whatever the window, the key and the fields.
    RollingValuesAreNotAStruct,
    /// `sample` is given `n` or a `fraction`, and not both: Python refuses both with `cannot
    /// specify both `n` and `fraction`` before it asks Polars, whatever the values, the receiver,
    /// the table and the engine, whether the table has rows or not, even where both are 0, in the
    /// expression method and in the list method alike. A call given neither takes one value, and a
    /// null literal counts as given.
    SampleTakesNOrAFraction,
    /// A `Struct` is filled by the strategy `forward` or `backward`: the others, `min`, `max`,
    /// `mean`, `zero` and `one`, Polars refuses where the `Struct` holds a null and leaves the
    /// `Struct` unchanged where it holds no null.
    StructIsFilledForwardOrBackward,
    /// Arithmetic with a `Struct` needs numeric fields: Polars refuses `abs`, `neg`, `sign`, `clip`
    /// and `pow` of a `Struct` whatever its fields are, and the operators of one that has a
    /// `String`, `Binary`, `Date`,
    /// `Datetime` or `Time` field. A `Struct` given as a bound of `clip` or as the exponent of
    /// `pow` is refused too, on which Polars errs or panics. Beside a null, Polars applies an
    /// operator to each field beside a null of its dtype, and gives a field of another dtype than
    /// it plans, or panics, which is refused for the operators and fields on which it does.
    StructArithmeticNeedsNumbers,
    /// A time zone is one Polars accepts: a name of the time zone database, or a fixed offset, and
    /// not the selector `*` for the `Datetime` a `str` method parses, which Polars refuses at
    /// execution on a row or where a format string with no offset is given, and gives nulls for in
    /// a call that is not `strict`.
    TimeZoneIsValid,
    /// The operands of a comparison, a difference, a fill and the bounds of an interval, the values
    /// of a condition, and the new values of a replacement and its default, where they are
    /// `Datetime` values, are in one time zone: Polars finds no supertype of two time zones.
    MomentsShareAZone,
    /// The keys that `unique` compares the rows by, where `subset` is given, are at least one:
    /// Polars refuses an empty list, and keys that are all selections of no column, `at least one
    /// key is required in a group_by operation`, at execution, whatever the rows are, and its
    /// streaming engine panics on them where `keep` is `any`, which is its default, or `first`, in
    /// either order of the rows; where `keep` is `last` or `none` the streaming engine gives the
    /// error the in-memory engine does. A call given no `subset` compares the rows by every
    /// column.
    UniqueKeysAreNotEmpty,
    /// A key of `unique` is not a numeric or a Boolean literal standing alone: Python reads the
    /// keys of `subset` as column names, selectors and expressions, and refuses an integer, a float
    /// or a Boolean, which is none of them, `cannot turn 'int' into selector`, before it asks
    /// Polars, whatever the rows. A literal given a dtype is an expression, and so is one that does
    /// not stand alone.
    UniqueKeyIsNotABareValue,
    /// `fill_null` is given a value or a strategy, and not both and not neither: Python refuses
    /// both, `cannot specify both `value` and `strategy``, and neither, `must specify either a
    /// fill `value` or `strategy``, before it asks Polars, whatever the rows, in the method of
    /// an expression and in the step alike. A `limit` given alone is neither, and is said so.
    FillNullTakesAValueOrAStrategy,
    /// The first column that `set_sorted` names is a column of the table: Polars marks that column
    /// alone as sorted where it executes the step, and refuses the step alone where the table lacks
    /// the name, `"zz" not found`, in the in-memory and the streaming engine, whether the table has
    /// rows or not. Schema resolution accepts the name. Polars accepts the query where a later step
    /// leaves a column unread (for example a `select`, `drop`, `group_by`, `unpivot`, `pivot` or
    /// aggregate that does so), or takes no row (for example `clear`, `head(0)` or a slice of
    /// length 0), and the walk refuses the step there too. The streaming engine also accepts it
    /// where no row reaches the claim: on a table with no rows before a `top_k`, a `bottom_k`, a
    /// `sort` with a limit of rows or a filter, and on rows that a filter keeps none of. A later
    /// column that the table lacks is accepted.
    FirstSortedColumnIsInTheTable,
    /// A `limit` of `fill_null` is given beside the strategy `forward` or `backward`, which are the
    /// strategies it bounds: Python refuses it beside any other strategy, and beside a value,
    /// `can only specify `limit` when strategy is set to 'backward' or 'forward'`, before it asks
    /// Polars, whatever the rows.
    FillNullLimitNeedsADirection,
    /// The dtype shifted and the dtype of the fill have no supertype. A `List`, an `Array`, a
    /// `Struct`, a `Binary`, a `Categorical` or an `Enum` is not shifted with a numeric literal
    /// without an explicit dtype; a `Binary`, a `Categorical` or an `Enum` is shifted with no fill,
    /// a string, a null of the dtype `Null` or a value of its own dtype, and with no numeric,
    /// Boolean, `Decimal`, `Date`, `Time`, `Datetime`, `Duration`, `List`, `Array` or `Struct`
    /// value, a literal with or without an explicit dtype, nor a null of such a dtype; and a value
    /// of a `Binary`, a `Categorical` or an `Enum` fills no column but a `String` column, a column
    /// of the dtype `Null` and one of its own dtype. Polars' development branch refuses all of
    /// these at schema resolution of the shift, except a `Struct` shifted with a numeric literal
    /// without an explicit dtype, which it resolves as the dtype of the literal, an upcast it marks
    /// to raise an error in 3.0; Polars 2.2.0 does not refuse any of them at schema resolution, and
    /// at execution refuses some, panics on some and gives a column for others. A `List`, an
    /// `Array` or a `Struct` shifted with a value of a class of the tables is left to the tables,
    /// which refuse a string as the fill of a `List` or an `Array`, as Polars does.
    ShiftFillMeetsTheShiftedDtype,
    /// Where Polars puts two values in one dtype, compares them or joins on them, a `Categorical`
    /// or an `Enum` of one side has the categories of that of the other: the name, the namespace
    /// and the physical dtype of the categories of a `Categorical`, and the categories in order of
    /// an `Enum`. Polars finds no supertype of two `Categorical` or `Enum` dtypes of other
    /// categories, refuses to compare or to join them at schema resolution or at execution, and
    /// panics on `unpivot`, `shift` with a `fill_value`, and `list.count_matches` of them, in the
    /// in-memory and the streaming engine. Polars takes some pairs that the rule refuses: a
    /// `shift` of zero rows, and `join_asof` of `by` columns of other categories of one physical
    /// dtype, which it matches by their codes. A `String` beside either is left to Polars.
    CategoriesAreTheSame,
    /// A string literal beside an `Enum`, where Polars casts it to the `Enum`, is one of its
    /// categories: in `<`, `<=`, `>`, `>=`, `is_between`, `replace`, `replace_strict`,
    /// `index_of`, `shift`, `extend_constant`, `list.set_union`,
    /// `list.set_symmetric_difference` and the values of a condition. Polars refuses another
    /// string at schema resolution or at execution, and gives a wrong value with no error in
    /// `index_of`, which gives the index of the first null, and in `shift`, `extend_constant` and
    /// the set methods, which hold a null in its place. `==`, `!=` and `is_in` take it. An `Enum`
    /// of more categories than the walk carries is left to Polars, and so is a literal whose
    /// value the document does not write, such as a connected value.
    EnumLiteralIsACategory,
    /// `fill_null` and `coalesce` of an `Enum` take no `String` literal, of a category or not:
    /// Polars plans a `String` at schema resolution and gives an `Enum` at execution, on which its
    /// streaming engine panics in a `group_by` or a `unique` that follows, and a `str` method
    /// fails. So is a list of strings literal that fills a `List` or an `Array` of an `Enum`, in
    /// `fill_null`, `coalesce` and `shift`. The frame step `fill_null` is refused the same, as it
    /// fills every column with a string literal.
    EnumFillTakesNoStringLiteral,
    /// The indices of a `gather` are integers: Polars refuses indices of any other dtype, `gather`
    /// indices must have integer dtype, at schema resolution, whatever the rows, in the in-memory
    /// and the streaming engine. A list literal of integers is a `Series` of `Int64`, so it is
    /// never refused.
    GatherIndicesAreWholeNumbers,
    /// `exclude` follows a selection of columns: `col`, `all`, `exclude`, `nth`, and `first` and
    /// `last` without names, with no method but `exclude` between them. Python refuses it after any
    /// other expression as it builds the expression, `expr ... is not a selector`.
    ExcludeFollowsASelection,
    /// The step `explode` is given a column: Polars refuses an empty list, `no columns provided in
    /// explode`, at schema resolution, whatever the rows, in the in-memory and the streaming
    /// engine.
    ExplodeTakesAColumn,
    /// A column of an `explode` is a `List` or an `Array`: Polars refuses a column of any other
    /// dtype, `explode` operation not supported for the dtype, at execution of a row, in the
    /// in-memory and the streaming engine, and accepts it where the table has no rows, which the
    /// rule refuses all the same.
    ExplodeTakesListsAndArrays,
    /// A column of an `unnest` is a `Struct`: Polars refuses a column of any other dtype at schema
    /// resolution, `invalid dtype: expected 'Struct'`, whatever the rows, in the in-memory and the
    /// streaming engine.
    UnnestTakesStructs,
    /// The columns an `unnest` gives have distinct names: a field of a `Struct` named as a column
    /// the step keeps, as a field of another `Struct` it unnests, or as the name another field is
    /// given with the separator, gives a name twice. Polars resolves the schema with the name once,
    /// and refuses it at execution, `column with name has more than one occurrence`, whatever the
    /// rows, in the in-memory and the streaming engine.
    UnnestFieldsMeetNoColumn,
    /// The names an `unpivot` gives its two columns are not the name of a column of the table,
    /// which the step reads as `on`, as `index` or leaves out, and are not one name: Polars refuses
    /// `duplicate column name` at schema resolution, whatever the rows, in the in-memory and the
    /// streaming engine. The names it gives them by default are `variable` and `value`.
    UnpivotNamesMeetNoColumn,
    /// `update` takes its keys in `on`, or in `left_on` and `right_on`, as many names in one as
    /// in the other, or none: Python takes `on` alone and ignores `left_on` and `right_on` beside
    /// it, refuses one of the two alone, `missing join columns for left frame` or `right frame`,
    /// before it asks Polars, and Polars refuses two lengths that differ, `the number of columns
    /// given as join key (left: 2, right:1) should be equal`, as the plan is built. Where `how`
    /// is not `full` and the second table has exactly as many columns as right keys are written,
    /// Python gives the first table back before it joins them, whatever the two lengths are.
    UpdateKeysArePaired,
    /// A column of `match_to_schema` that the table holds in another dtype than `schema` gives is
    /// cast to it from `Null`, from a naive `Datetime` to one in `UTC` or the reverse in the same
    /// time unit, by `integer_cast` to an integer dtype that holds every value of the column's, and
    /// by `float_cast` to a wider float, a `List` by its inner dtype. Polars refuses every other
    /// pair at schema resolution, `data type mismatch for column`, whatever the rows, in the
    /// in-memory and the streaming engine.
    MatchedColumnCastsToItsDtype,
    /// Each column of the `schema` of `match_to_schema` is a column of the table, or
    /// `missing_columns` inserts it: under `raise` Polars refuses the rest at schema resolution,
    /// `missing columns in`, whatever the rows, in the in-memory and the streaming engine.
    SchemaColumnsAreInTheTable,
    /// Each column of the table is a column of the `schema` of `match_to_schema`, or
    /// `extra_columns` leaves it out: under `raise` Polars refuses the rest at schema resolution,
    /// `extra columns in`, whatever the rows, in the in-memory and the streaming engine. A table
    /// that matches `schema` as a whole is given back before either check.
    TableColumnsAreInTheSchema,
    /// `update` takes each key name once in `on`, `left_on` and `right_on`: Polars refuses a name
    /// that `on` or `right_on` writes twice, `projections contained duplicate output name`, at
    /// schema resolution. A name that `left_on` alone writes twice Polars accepts. Where `how`
    /// is not `full` and the second table has exactly as many columns as right keys are written,
    /// Python gives the first table back with no update, before it joins by the keys.
    UpdateKeyNamesAreNotRepeated,
    /// A column that both tables of `update` hold takes the supertype of its two dtypes, which
    /// Python finds by `coalesce`, or with `include_nulls` by `when`: a `Binary`, a `Categorical`
    /// or an `Enum` has one with a `String`, the dtype `Null` and its own dtype, and with no
    /// other, and Polars refuses the rest at schema resolution, `failed to determine supertype`.
    /// Two `Struct`s of other field names, at any depth of a `Struct`, a `List` or an `Array`,
    /// `coalesce` refuses at schema resolution too, and `include_nulls` merges. A `Struct` of no
    /// field takes the fields of the other.
    UpdateColumnsShareADtype,
    /// `concat` and `union` with `how="vertical"` take tables of the same column names in the same
    /// order. Polars resolves the schema of tables of one width whose dtypes stand at the same
    /// positions under other names, and refuses them when it runs them; a later `head` or
    /// `select` can hide it, as a `head` does in the in-memory engine where the tables that give
    /// its rows have the same names, such as where one table alone has rows. Another number of
    /// columns Polars refuses at schema resolution.
    VerticalConcatColumnsMatch,
    /// `concat` and `union` with `how="vertical"` or `"diagonal"` take a column that is a
    /// `Decimal`, at any depth, at one precision and scale in every table that has it. Polars casts
    /// each later table to the precision and scale of the first table that has the column, with no
    /// error, in the in-memory and the streaming engine: where that dtype cannot hold a value, it
    /// rounds it or gives a null.
    ConcatDecimalsAreOneDtype,
    /// `concat` and `union` with `how="vertical_relaxed"` or `"diagonal_relaxed"` take columns that
    /// cast to their supertype. Polars finds the supertype of a column in all the tables, with the
    /// union of the fields of a `Struct`, resolves the schema, and casts each table to it. It fails
    /// when it runs on a value that does not cast, such as:
    ///
    /// - a `Duration`, a `List` or an `Array` cast to `String`;
    /// - a `Duration` cast to a `Date` or a `Datetime`;
    /// - a `Boolean` or a temporal value cast to a `Decimal`;
    /// - a temporal or a `Decimal` value cast to a `Struct`;
    /// - a number cast to a `Struct` of two fields or more, or of one field that is a `Struct`;
    /// - a temporal, `Decimal`, `Categorical`, `Enum`, `List`, `Array` or `Struct` value cast to a
    ///   `Binary`.
    ///
    /// A null and a table with no rows cast.
    ConcatCastsToTheSupertype,
    /// `concat` and `union` take no `strict`, which Polars deprecates.
    ConcatTakesNoStrict,
    /// `concat` and `union` with an `align` word, of two tables or more, take tables that have a
    /// column in common: Python refuses them otherwise as it builds the call, with "'align'
    /// strategy requires at least one common column".
    AlignTakesACommonColumn,
    /// `concat` and `union` with an `align` word take a column that two tables or more have in
    /// every table, so that it is a key of the alignment: Python joins the tables on the columns
    /// every table has, and Polars drops the values of a later table in a column that is no key,
    /// with no error, or refuses the join for a duplicate column name.
    AlignSharedColumnsAreKeys,
    /// The columns an `unpivot` turns into the one column of values have a supertype, as Polars
    /// finds it by taking each after the ones before: a `Binary`, a `Categorical` or an `Enum` has
    /// one with a `String`, the dtype `Null` and its own dtype, and with no other. Polars 2.2.0 and
    /// its development branch panic at schema resolution of an `unpivot` of columns that have none,
    /// whatever the rows, in the in-memory and the streaming engine.
    UnpivotValuesShareADtype,
    /// Polars broadcasts each scalar among the expressions that a call combines. The other
    /// expressions there give the same number of values as one another. A length that the data or
    /// the arguments decide does not count as the table's height. Such a length counts as equal to
    /// another one only where the two are known to be equal. Polars refuses a count that differs
    /// with "zip node received non-equal length inputs" at execution, except where the count is
    /// by chance the rows.
    ValuesMeetInCount,
    /// `bins` of `hist` is no `String` or `Struct` expression: Polars panics at execution where
    /// the bins hold a string that reads as no numeric value or any struct, or are a literal of
    /// one. Stricter than Polars, which takes strings that read as numeric values and a column of
    /// either dtype that holds no value.
    HistBinsAreNoStringOrStruct,
    /// `bins` of `hist` written as a list holds no null and increases as `Float64`, which Polars
    /// refuses at execution whatever the rows, and its edges are of one dtype as Python's `Series`
    /// takes them, which refuses a float where the first edge is an integer.
    HistBinsIncrease,
    /// `hist` is given `bins` or `bin_count` and not both, which Polars refuses at execution
    /// whatever the rows.
    HistTakesBinsOrABinCount,
    /// The `holidays` a business-day method is given are a `List` of `Date`: Polars refuses an
    /// expression of any other dtype, a numeric literal without an explicit dtype, a null, a
    /// `Date`, a `List` of another inner dtype or of lists, an `Array` and the others, at schema
    /// resolution, `dtype of holidays list must be List(Date)`, whatever the rows, in the in-memory
    /// and the streaming engine, whether the table has rows or not.
    HolidaysAreAListOfDates,
    /// A `week_mask` is seven Booleans, Monday first, each `True` or `False`: Python reads a
    /// sequence of Booleans of that length and refuses another length, `expected a sequence of
    /// length 7`, and a `None` among them, `'None' is not an instance of 'bool'`, before it asks
    /// Polars, whatever the dates, whether the table has rows or not.
    WeekMaskIsSevenFlags,
    /// A `week_mask` has a business day: Polars refuses a mask of seven `False` at execution, not
    /// at schema resolution, "`week_mask` must have at least one business day", in the in-memory
    /// and the streaming engine, whether the table has rows or not.
    WeekMaskHasABusinessDay,
    /// A window function is given an expression as long as its group, which a length that the data
    /// or the arguments decide is not, nor a scalar that a method took from a scalar, unless the
    /// window's `mapping_strategy` is `join` or `explode`.
    WindowInputIsNotCounted,
    /// A window function is given an expression as long as its input, which a `dt.replace` of a
    /// scalar widened by a component as long as the table is not.
    WindowInputIsNotWidened,
    /// `is_in` looks a value up in a `List` or an `Array`, one for each value or one for all of
    /// them, or in an imploded collection, and not in a collection nested as deeply as the
    /// expression it is applied to, as a column of its own dtype is.
    ///
    /// Python Polars 2.2.0 deprecates that form as ambiguous (pola-rs/polars#22149), asking for the
    /// collection imploded, and panics on one value looked up in another:
    /// `pl.lit(5).is_in(pl.lit(1))` builds a `Series` of an unknown dtype that it does not support.
    /// The catalogue omits the form, as the list of its omitted forms records, and the tables never
    /// execute it.
    IsInTakesAList,
    /// `item` is not applied to an expression whose count of values is known not to be 1, or, with
    /// `allow_empty`, 0 or 1: Polars refuses `item` at execution where it gets another number of
    /// values, `aggregation 'item' expected a single value`, in the in-memory and the streaming
    /// engine, whether the table has rows or not, in a `select`. In `agg` and `over` on a table
    /// with no rows, Polars has no group and refuses no count there. In a sort key, an `order_by`
    /// or the key of `sort_by` or `top_k_by` that is a scalar, it skips the count on a table with
    /// rows too. The rule is stricter than Polars in those places. A count that the rows or the
    /// data decide is left to Polars.
    ItemTakesOneValue,
    /// A `Datetime` built with time unit `ns` from literal components is one an `i64` of
    /// nanoseconds holds, and has no component that is not a literal: Polars converts the
    /// components with chrono, and unwraps the conversion of a `Datetime` that an `i64` of
    /// nanoseconds does not hold, which panics in every build.
    NanosecondMomentIsHeld,
    /// A `Datetime` with time unit `ns` that a string is parsed to, by a format string Polars
    /// parses with its own parser, has a year: that parser starts at the year 1 and sets another
    /// only for `%Y` and `%y`, a `Datetime` an `i64` of nanoseconds does not hold, which a build
    /// with overflow checks panics on and a release build wraps into another, whatever the string.
    NanosecondMomentHasAYear,
    /// A string is padded with zeros to no more characters than Polars writes: it writes the
    /// zeros through a formatting width of 16 bits, and panics where the padding is wider than
    /// 65,535 characters, in every build.
    ZfillWidthFits,
    /// `floordiv` and `truncdiv` of a numeric literal without an explicit dtype, or of an
    /// expression that keeps it dynamic, take no `Null`, `Categorical`, `Enum` or `Binary` divisor,
    /// and a float literal takes no `Boolean` one: Polars finds no dtype for both operands of these
    /// pairs, casts neither, and divides through a kernel that borrows the divisor as a `Series` of
    /// the dtype the dynamic literal falls back to, which panics in the in-memory and the streaming
    /// engine. Divide by a numeric value; for a `Null` or a `Boolean` divisor, the literal that is
    /// divided can also take an explicit dtype. The refusal of a `Boolean` is temporary, until
    /// Polars casts it beside a float literal (#723).
    OpenNumberFloorDivisorBecomesNumeric,
    /// A `Date`, a `Datetime`, a `Duration` or a `Time` is not shifted with `shift` and filled with
    /// a numeric literal without an explicit dtype, or an expression that keeps it dynamic, in any
    /// context: Polars resolves the shift as the dtype of the expression it shifts, builds the fill
    /// as another and its streaming engine panics where it reads the values, in some contexts and
    /// not in others. Give the fill a dtype, as `pl.lit(1, dtype=pl.Int64)` does, or give no fill.
    MomentIsNotShiftedInAnOpenNumber,
    /// A `Struct` is not a bound of `clip` applied to a literal: Polars reads the `Struct` as the
    /// bound of the numeric literal it clips through a kernel that borrows the literal's `Series`
    /// from it, and panics, in the in-memory and the streaming engine, where the literal is
    /// numeric, and refuses the clip of a string, a Boolean or a null. Clip the `Struct`'s field,
    /// or clip a column.
    StructIsNoBoundOfALiteral,
    /// A `Struct` is not filled with a numeric literal without an explicit dtype, or an expression
    /// that keeps it dynamic, where it is a key of a group by: Polars fills it with a `Struct` of
    /// the literal and its streaming engine panics where the filled `Struct` is a key of the
    /// groups, or refuses the cast of the literal to a `String` field. Fill the `Struct` with a
    /// `Struct`, or fill its fields.
    StructKeyIsNotFilledWithANumber,
    /// The `scale` of `str.to_decimal` is an integer `0 <= scale <= 38`, the digits of the
    /// `Decimal` it builds: Python cannot pass a negative scale on as the unsigned integer Polars
    /// asks for, and Polars refuses one above the precision it builds the `Decimal` with, whatever
    /// the string, whether the table has rows or not, in the in-memory and the streaming engine.
    DecimalScaleIsInRange,
    /// The `base` of `str.to_integer`, where it is a literal, is `2 <= base <= 36`: Polars casts
    /// it to a `UInt32`, strictly, and parses a string in one of those bases alone. It refuses
    /// another base when it parses a string, whatever the string is, and takes one that a
    /// `UInt32` holds where it parses none, as on a table with no rows, in the in-memory and the
    /// streaming engine.
    IntegerBaseIsInRange,
    /// The `seed` a method is given, where it is a literal, is an integer `seed >= 0`: Python
    /// passes the seed of `hash`, `rank`, `rolling_rank`, `rolling_rank_by`, `sample`,
    /// `list.sample` and `shuffle` on as a `UInt64` and refuses a negative one before it asks
    /// Polars, whatever the values, the `method` of a rank and the engine, whether the table has
    /// rows or not.
    SeedIsUnsigned,
    /// The path `json_path_match` is given, where it is a literal, is one Polars can compile: it
    /// compiles the path before it reads a row and refuses one it cannot, whatever the values,
    /// whether the table has rows or not, in the in-memory and the streaming engine. A string that
    /// is not JSON, or has no value at a path that compiles, gives a null at execution, which is
    /// for the data to decide.
    JsonPathIsValid,
    /// The dtype `strptime` is given is `Date`, `Datetime` or `Time`: Python reads it to choose the
    /// method it calls, and refuses any other before it asks Polars, whatever the string.
    StrptimeDtypeIsATime,
    /// The format string given to a method that parses a string as a `Date` or a `Datetime`, where
    /// it is `exact`, is one Polars can compile: it refuses a format with the hours or the minutes
    /// without the other, with the seconds and no hours, or with a 12-hour clock or a meridiem
    /// without the other, whatever the string, whether the table has rows or not, in the in-memory
    /// and the streaming engine. A format string that is not `exact`, and the format string of a
    /// `Time`, Polars does not compile so.
    TimeFormatIsReadable,
    /// A numeric literal without an explicit dtype is not given where Polars takes a `List` or an
    /// `Array` expression: as the indices `list.gather` takes, as the other array of `arr.dot`, or
    /// as the value that `list.concat` concatenates to an array. Polars refuses it, whatever the
    /// rows, in the in-memory and the streaming engine: for `list.gather` and `arr.dot` at schema
    /// resolution, as a scalar where a `List` of integers or an `Array` is expected; for
    /// `list.concat` at execution, even on a table with no rows, as a value with no supertype with
    /// the array, for it resolves the schema as a `List` of an unknown dtype.
    FlatNumberIsNoList,
    /// A method that matches many patterns at once, `str.extract_many`, `str.find_many` or
    /// `bin.find_many`, is not given `overlapping` and `leftmost` together: Python refuses the two
    /// set before it asks Polars, with "can not match overlapping patterns when leftmost ==
    /// True", whatever the rows.
    OverlappingIsNotLeftmost,
    /// The `replace_with` of `replace_many`, where it and the `patterns` are both list literals, is
    /// one string or as many strings as the patterns: Polars refuses any other length at execution,
    /// with "can't broadcast", whether the table has rows or not, in the in-memory and the
    /// streaming engine, and compares the lengths before it looks for a null. A null list literal
    /// as either gives nulls before that, whatever the other holds. A list that an expression gives
    /// is no list literal, and the rule judges no pair of which one is an expression: the rows
    /// decide the length of a list that an expression of the table's columns gives, and an
    /// expression that gives the same list on every table is left to Polars as well (#258).
    ReplacementListMeetsThePatterns,
    /// Where `replace_many` is given two list literals, no string among either is null once their
    /// lengths fit: Polars refuses one with "should not have nulls", whatever the rows. It accepts
    /// the one null of a list of replacements beside an empty list of patterns, which is broadcast
    /// to no pattern, and gives nulls where either list is a null list literal, whatever the other
    /// holds. A list that an expression gives is no list literal, and the rule judges no pair of
    /// which one is an expression: the rows decide what a list that an expression of the table's
    /// columns gives holds, and an expression that gives the same list on every table is left to
    /// Polars as well (#258).
    ReplacementListsHoldNoNull,
    /// `alias` is no part of a join's key or of a predicate of `join_where`, nor are `row_index`,
    /// `ones`, `zeros`, `date`, `time`, `cum_sum_horizontal`, `arg_sort_by` and a field of
    /// `struct` given by name, which Polars or Python makes with an alias, `arg_sort_by` in Polars'
    /// own Rust function: Polars refuses it wherever it
    /// is in the key or the predicate, whatever the rows, with `'alias' is not allowed in a
    /// join key, use 'with_columns' first`. The name methods are no alias, and a key may hold
    /// them after a column it reads.
    AliasIsNoJoinKey,
    /// `name.keep` is applied to an expression that reads a column: Polars finds the name it keeps
    /// in the first column the expression reads, and refuses one that reads none, a numeric
    /// literal, `len()` or a range of literals, with "`name.keep_name` expected at least one column
    /// name", whatever the rows, in the in-memory and the streaming engine, whether the table has
    /// rows or not.
    NameKeepNeedsAColumn,
    /// A column selected by its index is one the table holds: `first` and `last` need a column,
    /// and `nth` is given indices `-n <= i < n` for a table of `n` columns, unless `strict` is
    /// `False` and it leaves out the indices the table does not hold. Polars refuses any other,
    /// "cannot get the n-th column when schema has m columns", whatever the rows.
    ColumnPlaceIsInTheTable,
    /// `ones` and `zeros` are given a dtype Python has a one or a zero for: an integer, a float,
    /// `Boolean`, `String`, a `Decimal` that holds the value, or a `List` or an `Array` of them.
    /// Python has none for `Date`, `Datetime`, `Time`, `Duration`, `Null`, `Binary`,
    /// `Categorical`, `Enum` or `Struct`, and refuses it before it asks Polars, whatever the rows.
    /// A `List` or an `Array` of a dtype that has none is accepted by Python, which fills it with
    /// nulls.
    OneOrZeroFitsTheDtype,
    /// A pivot's aggregate reads the values it aggregates with `element()` and no column, by its
    /// name or by its index: Polars takes `first()` and `nth(0)`, `strict` set or not, there as it
    /// takes `element()`, and refuses every other form of `first`, `last` and `nth`, whatever the
    /// rows.
    PivotAggregateReadsNoColumn,
    /// `reinterpret` is given `signed` or a `dtype`, and not both and not neither. Python refuses
    /// both and neither, `reinterpret requires exactly one of `signed` or `dtype` to be specified`,
    /// before it asks Polars, whatever the receiver, the rows and the engine; a `signed` given as
    /// `None` is not given.
    ReinterpretTakesSignedOrADtype,
    /// A numeric literal without an explicit dtype, or an expression that keeps it dynamic, is
    /// not reinterpreted: Polars keeps such a literal in a dynamic dtype, and refuses a `dtype`
    /// for it at schema resolution and a `signed` at execution. Give the literal a dtype, as
    /// `pl.lit(1, dtype=pl.Int64)` does, cast it, or reinterpret a column or an aggregation.
    OpenNumberIsNotReinterpreted,
    /// `date_diff` counts between two `Time` values, or between two values that are each a `Date`
    /// or a `Datetime`, a `Null` beside each, and between `Time` values only in a unit shorter than
    /// a day. Polars refuses another pair, and a longer unit of `Time` values, at execution. Cast
    /// one value to the dtype of the other, or count in `hour` or a shorter unit.
    DateDiffTakesDatesOrTimes,
    /// With `as_array=True`, the `num_samples` of `linear_spaces` is the width of the `Array`,
    /// which Polars reads where the call is built of an integer literal, also cast to an integer
    /// dtype, but not of a `UInt128`. dageist takes the literal alone, without a cast: write an
    /// integer literal, or leave `as_array` as `False`.
    ArrayWidthIsALiteral,
    /// A bound of `time_ranges` is no `Struct`, which Polars panics on at execution in place of the
    /// error it gives of another dtype that is no `Time`. Give a field of the `Struct`, or a
    /// `Time`.
    TimeRangeBoundIsNoStruct,
    /// `join_asof` takes its key in `on`, or in `left_on` and `right_on`, and its `by` columns in
    /// `by`, or in `by_left` and `by_right` with as many names in one as in the other, or in none:
    /// Python takes `on` and `by` and ignores `left_on`, `right_on`, `by_left` and `by_right`
    /// beside them, without a message. It refuses a key given on one side only before it asks
    /// Polars, `you should pass the column to join on as an argument`, and Polars refuses `by`
    /// columns given on one side only and two lengths that differ at schema resolution.
    AsofKeysArePaired,
    /// The key of `join_asof` is numeric, temporal, `Boolean`, `String`, `Binary`, `Categorical`
    /// or `Enum`: Polars refuses a key of the dtype `Null`, a `List`, an `Array` or a `Struct` at
    /// execution, `asof join is only supported on primitive key types`, whether the table has rows
    /// or not, in the in-memory and the streaming engine.
    AsofKeyIsOrdered,
    /// `strategy="nearest"` takes the distance of two keys, which a `Boolean`, a `String`, a
    /// `Binary` and a `Categorical` have none of. Polars refuses such a key at execution, `AsOf
    /// strategy "nearest" is not supported`, and where `by` is given panics on it, whether the
    /// table has rows or not, in the in-memory and the streaming engine. A key whose dtype is not
    /// known is refused where `by` is given.
    AsofNearestNeedsADistance,
    /// `tolerance` is the largest distance of two matched keys: an integer or a float that is not
    /// negative, or a duration string. Polars takes the absolute value of a negative one and reads
    /// `True` as `1` and `False` as `0`, without an error. It refuses a float of `2^128` or more
    /// beside a key that is no float at execution, `could not extract number from any-value`.
    AsofToleranceIsADistance,
    /// A `tolerance` needs a key whose distance it bounds: a numeric one, a temporal one or an
    /// `Enum`, and a duration string a `Date`, a `Datetime`, a `Duration` or a `Time`. Polars
    /// refuses a number beside any other key at execution, panics at schema resolution where a
    /// duration string is given beside a key that is not temporal, and ignores a number beside a
    /// `Categorical` key in the in-memory engine where `by` is not given, without an error, where
    /// the streaming engine refuses it. A key whose dtype is not known is refused.
    AsofToleranceFitsTheKey,
    /// A numeric `tolerance` beside a `Decimal` key is read in units of the key's scale, so that
    /// `2` is `0.02` beside a key of the scale `2`: Polars takes it and matches other rows than
    /// the tolerance says. A `Decimal` of a scale above 0, or one whose scale is not known, takes
    /// no numeric `tolerance`.
    AsofToleranceIsNotScaled,
    /// `by` of `join_asof` names at least one column: the in-memory engine refuses an empty list
    /// on a table with rows, `height of column ... does not match`, and the streaming engine
    /// ignores it.
    AsofByIsNotEmpty,
    /// Where `join_asof` is given one `by` column, it is no `List`, `Array` or `Struct`: Polars
    /// refuses it at execution, `not yet implemented`, whether the table has rows or not, in the
    /// in-memory engine, and in the streaming engine where it does not know both tables as sorted
    /// alike by it. Where `sort` or `set_sorted` of the plan makes both known so, the streaming
    /// engine panics where the column holds values in both tables, and takes every other call.
    /// Where the sorted flag of each `DataFrame` is the only mark of the order, Polars reads the
    /// place of the nulls from the last row, and can refuse the call instead, such as one whose
    /// column holds nulls alone in one table, where the other has no rows or values sorted with
    /// nulls first. Two or more `by` columns may hold such a column. On tables that Polars knows
    /// as sorted by them, the streaming engine panics where it compares two values of that column,
    /// which takes values in both tables.
    AsofByColumnIsNotNestedAlone,
    /// A name that `by_left` writes twice is paired with the same name of `by_right` each time,
    /// and the other way round: Polars refuses two pairs that share one name and not the other at
    /// execution, `column with name has more than one occurrence`, whether the table has rows or
    /// not, in the in-memory and the streaming engine.
    AsofByNamesArePairedOnce,
    /// Each pair of `by` columns of `join_asof` has one dtype: Polars refuses two dtypes at
    /// execution, `mismatching dtypes`, except where their stored numbers are of one dtype, such
    /// as an `Int32` beside a `Date`, which it matches by those numbers, without an error.
    AsofByColumnsShareADtype,
    /// The path of a reader or a writer is not empty. Polars refuses an empty path.
    PathIsNotEmpty,
    /// The path of a reader or a writer names a local file: it has no scheme, such as `s3:` or
    /// `file:`. Polars reads `file:`, and a name before `://`, as a URL of a file or a cloud
    /// location, which a step document does not hold. The rule also refuses a relative name
    /// such as `sales:q1.parquet`, which Polars reads as a local file, so that a name before a
    /// colon is a scheme whatever follows. One letter before a colon is no scheme.
    PathIsNotAUrl,
    /// The path of a reader or a writer does not begin with `~`. Polars reads a first part `~` as
    /// the home folder of the user, so that the file that a document names would depend on the
    /// machine. The rule also refuses a name that begins with `~`, such as `~data.parquet`,
    /// which Polars reads as a file of that name.
    PathDoesNotBeginWithATilde,
    /// The path of a reader or a writer has no `..` part.
    PathHasNoParentPart,
    /// A relative path of a reader or a writer is names joined by `/`: it has no `.` part and no
    /// empty part.
    RelativePathHasPlainParts,
    /// A relative path of a reader or a writer is inside the folder of a workspace, so a query
    /// that has one needs a workspace.
    RelativePathNeedsAWorkspace,
    /// The counts of rows and of lines of a reader, such as `n_rows` and `skip_rows`, are not
    /// negative. Python takes each as an unsigned integer, and raises for a negative integer when
    /// the scan is built.
    RowCountIsUnsigned,
    /// The `row_index_offset` of a reader beside a `row_index_name` is in the range of the row
    /// index, a `UInt32`: Python takes it as one and raises for another integer when the scan is
    /// built. Without a name, Polars ignores the offset, whatever it is.
    RowIndexOffsetFitsTheIndex,
    /// The `schema` and the `schema_overrides` of a reader name each column once. Python takes
    /// each as a `dict`, which keeps one value for a key.
    SchemaColumnsAreNamedOnce,
    /// The `row_index_name` of a reader is not a column of its `schema`. Polars does not check it:
    /// it puts the row index in the place of that column. It then gives no error where it finds
    /// no column of the file left over, such as with `extra_columns` at `ignore`. Of a Parquet
    /// file it gives none either on a file with no row or with a key that the file lacks, and of
    /// a file of JSON lines it drops the keys that `schema` does not have.
    RowIndexNameIsNoSchemaColumn,
    /// The `row_index_name` of a reader of lines is not its `name`, the column of the lines,
    /// whose default is `line`. Polars does not check it: it puts the row index in the place of
    /// that column, gives the row index alone and no error.
    RowIndexNameIsNoLineColumn,
    /// The `separator` and the `eol_char` of a CSV reader are one byte each, and its
    /// `quote_char` one byte or empty, which turns quoting off. Polars splits a file at single
    /// bytes. Python refuses a longer `separator` or `quote_char` when the scan is built. It gives
    /// Polars the first byte of a longer `eol_char`, with no error.
    CsvByteIsOneByte,
    /// The `quote_char` of a CSV reader, where it is not empty, is neither its `separator` nor its
    /// `eol_char`, their defaults included. Polars does not check it, and reads the same byte as a
    /// quote and as the end of a field or a line, which can lose rows with no error. A `separator`
    /// that is the `eol_char` is not refused.
    QuoteCharDiffers,
    /// The `comment_prefix` of a CSV reader is not empty. Polars reads each line as a comment of
    /// an empty prefix, and gives a table of no rows where `raise_if_empty` is `False`.
    CommentPrefixIsNotEmpty,
    /// The `infer_schema_length` of `scan_csv` is at most 1,000,000 where Polars reads it.
    /// Polars' CSV reader reserves memory for that many rows before it reads one, and a large
    /// integer ends the process. `scan_ndjson` reserves none, and no rule bounds its length.
    InferSchemaLengthIsBounded,
    /// The `infer_schema_length` of `scan_ndjson` is `n >= 1`, or `None`. Python raises when the
    /// scan is built for `0`, beside `schema` too, where Polars' native reader reads each line of
    /// the file, and for a negative integer, which its binding takes as no unsigned integer.
    /// `scan_csv` takes `0`, which gives each column as a `String`.
    InferSchemaLengthIsPositive,
    /// The `new_columns` of a reader name each column once. Polars keeps one column for a name,
    /// and with `extra_columns` at `ignore` or `truncate_ragged_lines` at `True` it drops a column
    /// of the file with no error.
    NewColumnsAreNamedOnce,
    /// A reader with `has_header` at `False` has no `new_columns` that holds a name beside
    /// `schema`. Polars names the columns by `schema` there and does not read the names, and where
    /// their number is that of the columns of the file, it gives no error.
    NewColumnsBesideSchemaNeedAHeader,
    /// A reader has no `schema_overrides` beside `schema`. Polars does not read the overrides
    /// there, and gives no error.
    SchemaOverridesStandWithoutSchema,
    /// A reader has no `extra_columns` at `ignore` beside `truncate_ragged_lines` at `False`, as
    /// Python refuses the two together.
    IgnoredExtraColumnsAreTruncated,
    /// Each dtype of the `schema` and of the `schema_overrides` of a reader is one that Polars'
    /// reader of the file parses the file's text into. The CSV reader reads no value of `Null`,
    /// `Duration`, `Binary` or `List`, and refuses the rows of a file that has one. The reader of
    /// JSON lines reads no string of a file as a `Time` or a `Duration`, inside a `List` either:
    /// it refuses the rows of a file that has one, or gives it as null in a `List` beside
    /// `ignore_errors`, which also casts a number in a `List` into either.
    ReaderReadsTheDtype,
    /// `index_column` of `rolling`, `group_by_dynamic` and `Expr.rolling` names one column of the
    /// table. Polars panics on a pattern there as it builds `rolling` or `group_by_dynamic`, and
    /// refuses a name that the table lacks. `Expr.rolling` in a `select` refuses such a name too,
    /// and takes some patterns, such as one that matches one column, which the rule refuses.
    WindowIndexIsAColumn,
    /// The index column of `rolling`, `group_by_dynamic` and `Expr.rolling` is a `Date`, a
    /// `Datetime`, an `Int32` or an `Int64`, and that of `rolling` and `Expr.rolling` also a
    /// `UInt32` or a `UInt64`. Polars refuses another dtype, such as a `String`, at execution:
    /// for `rolling` and `group_by_dynamic` with rows and with none, and for `Expr.rolling` in a
    /// `select`. `Expr.rolling` can take one on a table of no rows, such as in `over`, which the
    /// rule refuses.
    WindowIndexIsADateOrInteger,
    /// Each key of `group_by` beside the index of a window grouping gives one value for each row.
    /// Polars does not broadcast these keys: on a table with rows a scalar key or a key of
    /// another count gives wrong rows, a `ShapeError` or a panic. The rule also refuses such a
    /// key where Polars takes it, as on a table with no rows.
    WindowKeyGivesEachRowAValue,
    /// A weekday as `start_by` of `group_by_dynamic` needs a `Date` or a `Datetime` index. Beside
    /// an integer index Polars places the windows at a count that no weekday names, in the
    /// in-memory and the streaming engine.
    WeekdayStartNeedsADate,
    /// The `compression_level` of a writer of a Parquet file is in the range of its
    /// `compression`: `0..=9` for `gzip`, `0..=11` for `brotli` and `1..=22` for `zstd`. The
    /// other words take no level, and Polars does not read one there. Python takes the level as
    /// an `Int32` for every word, and its binding casts a level of `gzip` to a `UInt8`, so that
    /// `256` is written as `0`.
    CompressionLevelFitsTheCompression,
    /// The `row_group_size` of a writer of a Parquet file and the `record_batch_size` of a writer
    /// of an IPC file are `0 <= n <= 2^32 - 1`, where Polars takes `0` as not given. Python takes
    /// each as an unsigned integer, and Polars counts the rows of a row group and of a record batch
    /// in a `UInt32`: it panics on a larger one at execution, on a table with no rows too.
    SizeInRowsFitsTheIndex,
    /// The `data_page_size` of a writer of a Parquet file is not negative. Python takes it as an
    /// unsigned integer.
    DataPageSizeIsUnsigned,
    /// The `metadata` of a writer of a Parquet file names each key once, as a Python `dict` holds
    /// a key once.
    MetadataKeysAreNamedOnce,
    /// The `metadata` of a writer of a Parquet file holds no key `ARROW:schema`. Polars reads the
    /// schema of a file from that key, so a value there can give a file that Polars cannot read.
    MetadataKeepsArrowSchema,
    /// A table written to a Parquet file holds no `Struct` with no field, at any depth. Polars
    /// refuses it at execution, on a table with no rows too.
    ParquetStructHasAField,
    /// A table written to a file of JSON lines holds no `Binary`, `Map` or extension dtype, at
    /// any depth. Polars writes no `Binary` to JSON and panics on one at execution where the table
    /// has a row; on a table with no rows it writes an empty file. A `Map` and an extension dtype
    /// can hold a `Binary` that the walk does not see. The rule reads the planned dtype of each
    /// column, and the walk refuses a set method of lists that takes `Binary` values from its
    /// second list, which the planned dtype would hide from the rule.
    JsonLinesHoldNoBinary,
    /// The `separator` and the `quote_char` of a CSV writer are no line end, ASCII letter or
    /// digit, `+`, `-` or `.`, and its `quote_char` is no `,` where `decimal_comma` is `True`.
    /// Polars writes these in numeric values, dates and Booleans and at the end of a line, and
    /// does not quote them there by default, so that the file can read back with other rows or
    /// fields and no error. A `separator` of `,` is allowed beside `decimal_comma`: Polars quotes
    /// such a value, except under a `quote_style` of `"never"`.
    CsvByteStandsApartFromValues,
    /// A table written to a CSV file holds no column of a `List`, an `Array`, a `Struct`, a
    /// `Duration`, a `Binary`, a `Map` or an extension dtype. Polars refuses a `List` and a
    /// `Struct` as it writes, a table with no rows too, and the others on a table with rows: on
    /// one with no rows it writes the header alone.
    CsvColumnDtypeIsWritten,
    /// The `compression_level` of a writer of a CSV file or of a file of JSON lines, which Polars
    /// compresses as a whole, is in `0..=9` for `gzip`, and in the range of a `UInt32` for `zstd`
    /// and `uncompressed`, as Python takes it. Polars' `gzip` panics on a level from 10 to
    /// `2^32 - 2`, on a table with no rows too, and writes `2^32 - 1` as its default level. Its
    /// `zstd` reads a level past 22 as 22, or past `2^31 - 1` as a fast level, and `uncompressed`
    /// reads none.
    ExternalCompressionLevelFitsTheCompression,
    /// A table written to a CSV file has a column. Polars refuses to write the rows of a table
    /// with no column, and writes a line end alone of one with no rows, which its reader
    /// refuses.
    CsvTableHasAColumn,
    /// The `separator` and the `quote_char` of a CSV writer are one byte each. Python's wrapper
    /// refuses another length when the write is planned.
    CsvWriterByteIsOneByte,
    /// The `quote_char` of a CSV writer is not its `separator`, their defaults included. Polars
    /// does not check it, and can write a file whose fields cannot be told apart.
    CsvWriterQuoteCharDiffers,
    /// The body of `cumulative_eval` is a scalar at schema resolution, as an aggregation is.
    /// Polars refuses another body there, `cumulative_eval` is not allowed with non-scalar output.
    CumulativeEvalBodyIsScalar,
    /// The body of `cumulative_eval` reads no column of the table where a group or a window
    /// evaluates the call: in `agg`, `having`, `over`, `Expr.rolling`, the time groupings, the
    /// aggregate of a `pivot` and another body, at any depth. Polars refuses it there at execution,
    /// and takes it on a table with no rows in its streaming engine, which the rule refuses too. In
    /// a `select`, the body reads the value of the last row of each prefix.
    CumulativeEvalBodyReadsNoColumnInAGroup,
    /// The body of `cumulative_eval` takes only calls that keep its dtype where Polars runs it on
    /// no prefix, as where no prefix holds `min_samples` values: with another, such as `cum_sum`,
    /// `rank` or `product`, Polars gives `Null` values in place of the planned dtype there, and can
    /// panic there or in a later call. So do two forms of calls that it takes otherwise:
    /// `bin_intervals` given a count, and `fill_null` with `min`, `max` or `mean`. So does a
    /// condition or `fill_nan` one part of which is one value for each prefix, such as an
    /// aggregation or a column, beside another that is a value for each element, or a literal of
    /// several values. A part is taken for a literal only where it is `lit` or a connected value
    /// and the calls that keep one. A part of which the walk cannot tell what it gives is refused
    /// too: a connected list, a call of a literal or of written values beyond those, `first` given
    /// columns, a part that holds a call whose number of values the data decide, such as
    /// `drop_nulls` or `head`, with no aggregation after it, and `is_in` or `sort_by` given an
    /// expression that is no literal. Each argument of a call in a part is judged so by itself. In
    /// a `select` at `min_samples=0` Polars runs the body on every prefix, and the call stands. In
    /// a group or a window the rule holds at each `min_samples`, which is stricter than Polars by
    /// design: nothing can be asked there.
    CumulativeEvalBodyKeepsItsDtype,
    /// In the body of `cumulative_eval`, `over` partitions by no column of the table, at any depth:
    /// Polars evaluates the partitions on a frame of no columns there and refuses the column at
    /// execution, in a `select` too. It takes a column in `order_by`.
    CumulativeEvalWindowReadsNoColumn,
    /// Where a group or a window evaluates it, `cumulative_eval` follows no scalar: no
    /// aggregation, literal, connected value or `len()`. Polars plans the dtype of the body there,
    /// but computes a `List` for each group or, in an `agg` of its streaming engine, reads the
    /// values of earlier groups, with no error, and a call after it can read past the end of a
    /// buffer. The walk refuses every value that it takes for a scalar, which holds a few that
    /// Polars computes rightly, such as `sum().head(2)`. In a `select`, a scalar is right.
    ///
    /// Two checks hold the rule, as it is one of memory: the walk, and the check of the plans of
    /// each built step, which finds a `cumulative_eval` of what Polars plans as a scalar in a group
    /// where the walk could not tell the shape of the value.
    CumulativeEvalFollowsNoScalarInAGroup,
    /// `field` stands in an item of `struct.eval` or `struct.with_fields`, whose `Struct` it reads
    /// a field of. Polars refuses it elsewhere at schema resolution, but for `field([])`, which
    /// gives no column there.
    FieldStandsInAStructBody,
    /// `field` stands in no body of elements inside a struct body. The body of an `Eval` is
    /// evaluated with the state of the struct around it, which no `Eval` clears
    /// (`polars-expr/src/expressions/eval.rs`), so `field` there reads the fields of the struct by
    /// the positions of the elements (`field.rs`): the in-memory engine gives an element the field
    /// of another row, and Polars refuses the other bodies.
    FieldStandsInNoElementBody,
    /// Where the `Struct` that a struct body follows may not have one value for each row, as a
    /// literal, an aggregated and a filtered one have not, no item reads a column, `element()` or
    /// `len()`. Polars evaluates an item on the table around the call, so the item has the rows of
    /// that table or of the group: the in-memory engine refuses it, or gives the struct's number of
    /// values where the streaming engine gives that of the rows (`structeval.rs`,
    /// `evaluate_impl`).
    StructBodyMeetsTheRows,
    /// After a literal `Struct` that a group or a window evaluates, each item is made of fields,
    /// literals and elementwise calls on them. `StructEvalExpr::evaluate_on_groups_impl` takes the
    /// items by their state, and an item that is no literal and no aggregation beside a literal
    /// struct reaches `apply_elementwise`, which panics on `aggregated == self.is_scalar()`; the
    /// engines differ on an aggregated one.
    LiteralStructInAGroupTakesLiterals,
    /// In a group or a window, `struct.eval` and `struct.with_fields` follow no value that is made
    /// of a field of a `Struct` of one value for each group and that Polars does not plan as a
    /// scalar. Polars holds such a field as one value for each group and plans it as no scalar
    /// (`field.rs`, `is_scalar`), so `StructEvalExpr` reaches `apply_elementwise`, which panics on
    /// `aggregated == self.is_scalar()`.
    StructBodyFollowsNoFieldOfOneValueInAGroup,
    /// In a group, an item of `struct.eval` and `struct.with_fields` is one value for each group
    /// only where Polars holds the `Struct` so: an aggregation, or a field of such a `Struct`,
    /// followed by arithmetic but `pow`, comparisons, logic, casts, output names, null tests and
    /// struct calls alone. In
    /// `rolling`, the time groupings and `Expr.rolling`, any other `Struct` and each item are made
    /// row by row too. Polars otherwise collects what each group gives without a dtype
    /// (`structeval.rs`, `apply_group_aware`), and over no group it can give `Null` values in
    /// place of the planned `Struct`. A window inside a group loses the dtype as the group does,
    /// and a window that no group stands around evaluates no empty table (`window.rs`). Such a
    /// window exempts nothing that an `Expr.rolling` in it holds: the windows of that
    /// `Expr.rolling` can each be empty on a table with rows. A window in a body of a list or an
    /// array has no group where each list is empty.
    StructBodyKeepsItsDtypeOverNoGroup,
    /// In a group or a window, each item of `struct.eval` and `struct.with_fields` after a
    /// `Struct` of one value for each group is made of fields, literals, aggregations and
    /// arithmetic, comparisons, logic, casts and output names on them. A field there is one value
    /// for each group that Polars plans as no scalar, and a function of several inputs on it
    /// asserts in a debug build and gives the elements of a `List` in place of the list in the
    /// release (`apply.rs`, `apply_multiple_elementwise`).
    StructOfOneValueTakesOperatorsInAGroup,
    /// `min_samples` of `cumulative_eval` is `>= 0`: Python refuses a negative one before Polars is
    /// asked, as it takes an unsigned integer.
    CumulativeEvalMinSamplesIsUnsigned,
    /// The path of a writer with `check_extension` has an ending that fits its `compression`:
    /// `.gz` or none for `gzip`, `.zst` or none for `zstd`, and no `.gz`, `.zst` or `.zstd` for
    /// `uncompressed`. Polars checks this for a path that it opens, and not for an opened file,
    /// which the engine gives it.
    ExtensionFitsTheCompression,
    /// The `float_precision` of a CSV writer is `0 <= n <= 65535`. Python takes it as an
    /// unsigned integer, and Polars formats a float with at most that many decimals: it panics
    /// on a larger one where a float column has a value.
    FloatPrecisionFits,
    /// The `line_terminator` of a CSV writer is not empty, holds neither the `separator` nor the
    /// `quote_char`, their defaults included, and holds a character apart from ASCII letters,
    /// digits, `+`, `-`, `.` and, where `decimal_comma` is `True`, `,`. Polars writes it after
    /// each row as it is, so a reader cannot always tell the end of a row from a separator, a
    /// quote or a value.
    LineTerminatorEndsARow,
    /// The `null_value` of a CSV writer holds no `quote_char`, and no `separator` or character
    /// of a line end unless `quote_style` is `"always"`. Polars writes it as it is, without
    /// escaping it, and quotes it only there, so that the file can read back with other rows or
    /// fields and no error.
    NullValueNeedsNoQuotes,
    /// A CSV writer with `decimal_comma` and `float_scientific` at `True` has a
    /// `float_precision`. Without one, Polars' writer of such a float does not clear its buffer,
    /// and writes each float of a column after those before it. The rule goes when the pinned
    /// release clears the buffer of `float_serializer_no_precision_scientific_decimal_comma`.
    ScientificDecimalCommaNeedsAPrecision,
    /// The text that the `date_format`, `time_format` or `datetime_format` of a CSV writer
    /// writes as it is holds no `quote_char`, and no `separator` or character of a line end
    /// under a `quote_style` of `"necessary"`, the default, or `"never"`. Polars escapes no
    /// temporal value and quotes it only under `"always"` and `"non_numeric"`, so that the file
    /// can read back with other rows or fields and no error.
    TemporalFormatNeedsNoQuotes,
}

impl Rule {
    /// Every rule, in the order the tables list them.
    pub const ALL: [Self; 210] = [
        Self::AliasIsNoJoinKey,
        Self::AlignSharedColumnsAreKeys,
        Self::AlignTakesACommonColumn,
        Self::AggregatedBodyIsNoConstant,
        Self::AngleIsNotOfAStruct,
        Self::AppendWithoutUpcastMeetsOneDtype,
        Self::ArrayCutIsOfAConstant,
        Self::ArrayPlaceIsInTheWidth,
        Self::ArrayCutKeepsItsDtype,
        Self::ArrayInterpolateKeepsItsDtype,
        Self::ArraysMeetAtOneWidth,
        Self::ArrayWidthIsALiteral,
        Self::ArgSortByNamesItsFirstKey,
        Self::AsofByColumnIsNotNestedAlone,
        Self::AsofByColumnsShareADtype,
        Self::AsofByIsNotEmpty,
        Self::AsofByNamesArePairedOnce,
        Self::AsofKeyIsOrdered,
        Self::AsofKeysArePaired,
        Self::AsofNearestNeedsADistance,
        Self::AsofToleranceFitsTheKey,
        Self::AsofToleranceIsADistance,
        Self::AsofToleranceIsNotScaled,
        Self::BinArgumentIsValid,
        Self::BinBreaksAreValid,
        Self::BinCountIsWithinBounds,
        Self::BinCountTakesNumeric,
        Self::BinLabelsAreOneForEachBin,
        Self::BodyGivesOneColumn,
        Self::ArrayEvalBodyIsLengthPreserving,
        Self::BoundNeedsADtype,
        Self::CatMethodTakesCategories,
        Self::CatToTakesCategories,
        Self::CatToTakesCodes,
        Self::ColumnInABodyMeetsTheRows,
        Self::ColumnPlaceIsInTheTable,
        Self::CommentPrefixIsNotEmpty,
        Self::CompressionLevelFitsTheCompression,
        Self::ConcatArrMeetsOneDtype,
        Self::ConcatCastsToTheSupertype,
        Self::ConcatDecimalsAreOneDtype,
        Self::ConcatTakesNoStrict,
        Self::ConditionPredicateIsBoolean,
        Self::CsvByteIsOneByte,
        Self::CsvByteStandsApartFromValues,
        Self::CsvColumnDtypeIsWritten,
        Self::CsvTableHasAColumn,
        Self::CsvWriterByteIsOneByte,
        Self::CsvWriterQuoteCharDiffers,
        Self::CumulativeEvalBodyIsScalar,
        Self::CumulativeEvalBodyKeepsItsDtype,
        Self::CumulativeEvalBodyReadsNoColumnInAGroup,
        Self::CumulativeEvalFollowsNoScalarInAGroup,
        Self::CumulativeEvalMinSamplesIsUnsigned,
        Self::CumulativeEvalWindowReadsNoColumn,
        Self::DataPageSizeIsUnsigned,
        Self::DateDiffTakesDatesOrTimes,
        Self::DecimalScaleIsInRange,
        Self::DurationIsValid,
        Self::ElementDtypeIsImplemented,
        Self::ElementDtypeIsMeasured,
        Self::CastGivesTheNamedDtype,
        Self::DtypeOfEachValueIsRead,
        Self::NestedStructsShareFields,
        Self::ElementOnlyInABody,
        Self::EwmDecayIsValid,
        Self::ExcludeFollowsASelection,
        Self::ExplodeTakesAColumn,
        Self::ExplodeTakesListsAndArrays,
        Self::ExtensionFitsTheCompression,
        Self::ExternalCompressionLevelFitsTheCompression,
        Self::FieldIndexIsInTheStruct,
        Self::FieldIsOfTheStruct,
        Self::FieldNamesFitTheStruct,
        Self::FieldStandsInAStructBody,
        Self::FieldStandsInNoElementBody,
        Self::FillNullLimitNeedsADirection,
        Self::FillNullTakesAValueOrAStrategy,
        Self::FilterPredicateIsBoolean,
        Self::FirstSortedColumnIsInTheTable,
        Self::FlatNumberIsNoList,
        Self::FloatPrecisionFits,
        Self::FoldedFunctionIsNoJoinKey,
        Self::FormatPlacesAreTheArguments,
        Self::GatherIndicesAreWholeNumbers,
        Self::GroupKeysDependOnTheTable,
        Self::GroupWindowReadsTheTable,
        Self::GroupedNamesAreDistinct,
        Self::HavingCastsToBoolean,
        Self::HavingGivesOneValue,
        Self::HistBinsAreNoStringOrStruct,
        Self::HistBinsIncrease,
        Self::HistTakesBinsOrABinCount,
        Self::HolidaysAreAListOfDates,
        Self::IgnoredExtraColumnsAreTruncated,
        Self::InferSchemaLengthIsBounded,
        Self::InferSchemaLengthIsPositive,
        Self::IntegerBaseIsInRange,
        Self::IsInTakesAList,
        Self::ItemTakesOneValue,
        Self::JoinKeyNamesAreNotRepeated,
        Self::JoinWherePredicateIsElementwise,
        Self::JoinWherePredicateIsNoSelection,
        Self::JoinWhereTakesAPredicate,
        Self::JsonEncodeTakesNoBinary,
        Self::JsonLinesHoldNoBinary,
        Self::JsonPathIsValid,
        Self::KeptOrderNeedsKeysOfTheRows,
        Self::KeyFlagsAreOneForEachKey,
        Self::KeyIsElementwise,
        Self::KeyMatchesTheValues,
        Self::LineTerminatorEndsARow,
        Self::ListFilterPredicateIsBoolean,
        Self::LiteralBesideValuesInAGroup,
        Self::LiteralStructInAGroupTakesLiterals,
        Self::LookupListIsTyped,
        Self::MatchedColumnCastsToItsDtype,
        Self::MetadataKeepsArrowSchema,
        Self::MetadataKeysAreNamedOnce,
        Self::MomentIsNotShiftedInAnOpenNumber,
        Self::MomentsShareAZone,
        Self::NameKeepNeedsAColumn,
        Self::NanosecondMomentIsHeld,
        Self::NanosecondMomentHasAYear,
        Self::NewColumnsAreNamedOnce,
        Self::NewColumnsBesideSchemaNeedAHeader,
        Self::NullValueNeedsNoQuotes,
        Self::OneColumnIsNeeded,
        Self::OneOrZeroFitsTheDtype,
        Self::OpenNumberFloorDivisorBecomesNumeric,
        Self::OpenNumberIsNotReinterpreted,
        Self::OverlappingIsNotLeftmost,
        Self::ParameterTakesOneValue,
        Self::ParquetStructHasAField,
        Self::PathDoesNotBeginWithATilde,
        Self::PathHasNoParentPart,
        Self::PathIsNotAUrl,
        Self::PathIsNotEmpty,
        Self::PatternIsValid,
        Self::PivotAggregateGivesOneValue,
        Self::PivotAggregateReadsNoColumn,
        Self::PlaceIsNotAStruct,
        Self::QuoteCharDiffers,
        Self::RangeIsValid,
        Self::ReaderReadsTheDtype,
        Self::ReinterpretTakesSignedOrADtype,
        Self::RelativePathHasPlainParts,
        Self::RelativePathNeedsAWorkspace,
        Self::ReplacementListMeetsThePatterns,
        Self::ReplacementListsHoldNoNull,
        Self::ReplacementValuesMatchInNumber,
        Self::ReshapeDimensionsAreValid,
        Self::RollingKeyMatchesTheValues,
        Self::RollingMinSamplesFitsTheWindow,
        Self::RollingStandsInNoElementBody,
        Self::RollingValuesAreNotAStruct,
        Self::RowCountIsUnsigned,
        Self::RowIndexNameIsNoLineColumn,
        Self::RowIndexNameIsNoSchemaColumn,
        Self::RowIndexOffsetFitsTheIndex,
        Self::SampleTakesNOrAFraction,
        Self::SchemaColumnsAreInTheTable,
        Self::SchemaColumnsAreNamedOnce,
        Self::SchemaOverridesStandWithoutSchema,
        Self::ScientificDecimalCommaNeedsAPrecision,
        Self::SeedIsUnsigned,
        Self::ShiftFillMeetsTheShiftedDtype,
        Self::CategoriesAreTheSame,
        Self::EnumLiteralIsACategory,
        Self::EnumFillTakesNoStringLiteral,
        Self::SizeInRowsFitsTheIndex,
        Self::StrptimeDtypeIsATime,
        Self::StructArithmeticNeedsNumbers,
        Self::StructBodyFollowsNoFieldOfOneValueInAGroup,
        Self::StructBodyKeepsItsDtypeOverNoGroup,
        Self::StructBodyMeetsTheRows,
        Self::StructIsFilledForwardOrBackward,
        Self::StructIsNoBoundOfALiteral,
        Self::StructKeyIsNotFilledWithANumber,
        Self::StructOfOneValueTakesOperatorsInAGroup,
        Self::TableColumnsAreInTheSchema,
        Self::TemporalFormatNeedsNoQuotes,
        Self::TimeFormatIsReadable,
        Self::TimeRangeBoundIsNoStruct,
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
        Self::UpdateColumnsShareADtype,
        Self::UpdateKeyNamesAreNotRepeated,
        Self::UpdateKeysArePaired,
        Self::ValuesMeetInCount,
        Self::VerticalConcatColumnsMatch,
        Self::WeekMaskHasABusinessDay,
        Self::WeekMaskIsSevenFlags,
        Self::WeekdayStartNeedsADate,
        Self::WindowInputIsNotCounted,
        Self::WindowInputIsNotWidened,
        Self::WindowIndexIsAColumn,
        Self::WindowIndexIsADateOrInteger,
        Self::WindowKeyGivesEachRowAValue,
        Self::WrittenNamesAreDistinct,
        Self::ZfillWidthFits,
    ];

    /// The name the tables give the rule.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ColumnPlaceIsInTheTable => "column-place-is-in-the-table",
            Self::CommentPrefixIsNotEmpty => "comment-prefix-is-not-empty",
            Self::OneOrZeroFitsTheDtype => "one-or-zero-fits-the-dtype",
            Self::PivotAggregateReadsNoColumn => "pivot-aggregate-reads-no-column",
            Self::PivotAggregateGivesOneValue => "pivot-aggregate-gives-one-value",
            Self::ConditionPredicateIsBoolean => "condition-predicate-is-boolean",
            Self::CsvByteIsOneByte => "csv-byte-is-one-byte",
            Self::IgnoredExtraColumnsAreTruncated => "ignored-extra-columns-are-truncated",
            Self::InferSchemaLengthIsBounded => "infer-schema-length-is-bounded",
            Self::InferSchemaLengthIsPositive => "infer-schema-length-is-positive",
            Self::NewColumnsAreNamedOnce => "new-columns-are-named-once",
            Self::NewColumnsBesideSchemaNeedAHeader => "new-columns-beside-schema-need-a-header",
            Self::ReaderReadsTheDtype => "reader-reads-the-dtype",
            Self::SchemaOverridesStandWithoutSchema => "schema-overrides-stand-without-schema",
            Self::DateDiffTakesDatesOrTimes => "date-diff-takes-dates-or-times",
            Self::ArrayWidthIsALiteral => "array-width-is-a-literal",
            Self::TimeRangeBoundIsNoStruct => "time-range-bound-is-no-struct",
            Self::DecimalScaleIsInRange => "decimal-scale-is-in-range",
            Self::DurationIsValid => "duration-is-valid",
            Self::ElementDtypeIsImplemented => "element-dtype-is-implemented",
            Self::ElementDtypeIsMeasured => "element-dtype-is-measured",
            Self::CastGivesTheNamedDtype => "cast-gives-the-named-dtype",
            Self::DtypeOfEachValueIsRead => "dtype-of-each-value-is-read",
            Self::NestedStructsShareFields => "nested-structs-share-fields",
            Self::AggregatedBodyIsNoConstant => "aggregated-body-is-no-constant",
            Self::ListFilterPredicateIsBoolean => "list-filter-predicate-is-boolean",
            Self::AliasIsNoJoinKey => "alias-is-no-join-key",
            Self::AlignSharedColumnsAreKeys => "align-shared-columns-are-keys",
            Self::AlignTakesACommonColumn => "align-takes-a-common-column",
            Self::NameKeepNeedsAColumn => "name-keep-needs-a-column",
            Self::AngleIsNotOfAStruct => "angle-is-not-of-a-struct",
            Self::AppendWithoutUpcastMeetsOneDtype => "append-without-upcast-meets-one-dtype",
            Self::ConcatArrMeetsOneDtype => "concat-arr-meets-one-dtype",
            Self::ConcatCastsToTheSupertype => "concat-casts-to-the-supertype",
            Self::ConcatDecimalsAreOneDtype => "concat-decimals-are-one-dtype",
            Self::ConcatTakesNoStrict => "concat-takes-no-strict",
            Self::VerticalConcatColumnsMatch => "vertical-concat-columns-match",
            Self::FormatPlacesAreTheArguments => "format-places-are-the-arguments",
            Self::ArrayCutIsOfAConstant => "array-cut-is-of-a-constant",
            Self::ArrayPlaceIsInTheWidth => "array-place-is-in-the-width",
            Self::ArrayCutKeepsItsDtype => "array-cut-keeps-its-dtype",
            Self::ArrayInterpolateKeepsItsDtype => "array-interpolate-keeps-its-dtype",
            Self::PlaceIsNotAStruct => "place-is-not-a-struct",
            Self::ArraysMeetAtOneWidth => "arrays-meet-at-one-width",
            Self::AsofByColumnIsNotNestedAlone => "asof-by-column-is-not-nested-alone",
            Self::AsofByColumnsShareADtype => "asof-by-columns-share-a-dtype",
            Self::AsofByIsNotEmpty => "asof-by-is-not-empty",
            Self::AsofByNamesArePairedOnce => "asof-by-names-are-paired-once",
            Self::AsofKeyIsOrdered => "asof-key-is-ordered",
            Self::AsofKeysArePaired => "asof-keys-are-paired",
            Self::AsofNearestNeedsADistance => "asof-nearest-needs-a-distance",
            Self::AsofToleranceFitsTheKey => "asof-tolerance-fits-the-key",
            Self::AsofToleranceIsADistance => "asof-tolerance-is-a-distance",
            Self::AsofToleranceIsNotScaled => "asof-tolerance-is-not-scaled",
            Self::BinArgumentIsValid => "bin-argument-is-valid",
            Self::BinBreaksAreValid => "bin-breaks-are-valid",
            Self::BinCountIsWithinBounds => "bin-count-is-within-bounds",
            Self::BinCountTakesNumeric => "bin-count-takes-numeric",
            Self::BinLabelsAreOneForEachBin => "bin-labels-are-one-for-each-bin",
            Self::BoundNeedsADtype => "bound-needs-a-dtype",
            Self::CatMethodTakesCategories => "cat-method-takes-categories",
            Self::CatToTakesCategories => "cat-to-takes-categories",
            Self::CatToTakesCodes => "cat-to-takes-codes",
            Self::ElementOnlyInABody => "element-only-in-a-body",
            Self::BodyGivesOneColumn => "body-gives-one-column",
            Self::ArrayEvalBodyIsLengthPreserving => "array-eval-body-is-length-preserving",
            Self::ColumnInABodyMeetsTheRows => "column-in-a-body-meets-the-rows",
            Self::RollingStandsInNoElementBody => "rolling-stands-in-no-element-body",
            Self::ArgSortByNamesItsFirstKey => "arg-sort-by-names-its-first-key",
            Self::EwmDecayIsValid => "ewm-decay-is-valid",
            Self::FieldIndexIsInTheStruct => "field-index-is-in-the-struct",
            Self::FieldIsOfTheStruct => "field-is-of-the-struct",
            Self::FieldNamesFitTheStruct => "field-names-fit-the-struct",
            Self::FillNullLimitNeedsADirection => "fill-null-limit-needs-a-direction",
            Self::FillNullTakesAValueOrAStrategy => "fill-null-takes-a-value-or-a-strategy",
            Self::FilterPredicateIsBoolean => "filter-predicate-is-boolean",
            Self::FirstSortedColumnIsInTheTable => "first-sorted-column-is-in-the-table",
            Self::FlatNumberIsNoList => "flat-number-is-no-list",
            Self::FoldedFunctionIsNoJoinKey => "folded-function-is-no-join-key",
            Self::GatherIndicesAreWholeNumbers => "gather-indices-are-whole-numbers",
            Self::GroupKeysDependOnTheTable => "group-keys-depend-on-the-table",
            Self::GroupWindowReadsTheTable => "group-window-reads-the-table",
            Self::GroupedNamesAreDistinct => "grouped-names-are-distinct",
            Self::HavingCastsToBoolean => "having-casts-to-boolean",
            Self::HavingGivesOneValue => "having-gives-one-value",
            Self::HistBinsAreNoStringOrStruct => "hist-bins-are-no-string-or-struct",
            Self::HistBinsIncrease => "hist-bins-increase",
            Self::HistTakesBinsOrABinCount => "hist-takes-bins-or-a-bin-count",
            Self::HolidaysAreAListOfDates => "holidays-are-a-list-of-dates",
            Self::IntegerBaseIsInRange => "integer-base-is-in-range",
            Self::JsonEncodeTakesNoBinary => "json-encode-takes-no-binary",
            Self::JsonPathIsValid => "json-path-is-valid",
            Self::JsonLinesHoldNoBinary => "json-lines-hold-no-binary",
            Self::IsInTakesAList => "is-in-takes-a-list",
            Self::ItemTakesOneValue => "item-takes-one-value",
            Self::JoinKeyNamesAreNotRepeated => "join-key-names-are-not-repeated",
            Self::JoinWherePredicateIsElementwise => "join-where-predicate-is-elementwise",
            Self::JoinWherePredicateIsNoSelection => "join-where-predicate-is-no-selection",
            Self::JoinWhereTakesAPredicate => "join-where-takes-a-predicate",
            Self::KeptOrderNeedsKeysOfTheRows => "kept-order-needs-keys-of-the-rows",
            Self::KeyFlagsAreOneForEachKey => "key-flags-are-one-for-each-key",
            Self::KeyIsElementwise => "key-is-elementwise",
            Self::KeyMatchesTheValues => "key-matches-the-values",
            Self::LiteralBesideValuesInAGroup => "literal-beside-values-in-a-group",
            Self::LookupListIsTyped => "lookup-list-is-typed",
            Self::MatchedColumnCastsToItsDtype => "matched-column-casts-to-its-dtype",
            Self::MomentsShareAZone => "moments-share-a-zone",
            Self::NanosecondMomentIsHeld => "nanosecond-moment-is-held",
            Self::NanosecondMomentHasAYear => "nanosecond-moment-has-a-year",
            Self::OneColumnIsNeeded => "one-column-is-needed",
            Self::ParameterTakesOneValue => "parameter-takes-one-value",
            Self::PatternIsValid => "pattern-is-valid",
            Self::PathDoesNotBeginWithATilde => "path-does-not-begin-with-a-tilde",
            Self::PathHasNoParentPart => "path-has-no-parent-part",
            Self::PathIsNotAUrl => "path-is-not-a-url",
            Self::PathIsNotEmpty => "path-is-not-empty",
            Self::RelativePathHasPlainParts => "relative-path-has-plain-parts",
            Self::RelativePathNeedsAWorkspace => "relative-path-needs-a-workspace",
            Self::RangeIsValid => "range-is-valid",
            Self::OverlappingIsNotLeftmost => "overlapping-is-not-leftmost",
            Self::ReplacementListMeetsThePatterns => "replacement-list-meets-the-patterns",
            Self::ReplacementListsHoldNoNull => "replacement-lists-hold-no-null",
            Self::ReplacementValuesMatchInNumber => "replacement-values-match-in-number",
            Self::ReshapeDimensionsAreValid => "reshape-dimensions-are-valid",
            Self::RollingKeyMatchesTheValues => "rolling-key-matches-the-values",
            Self::RollingMinSamplesFitsTheWindow => "rolling-min-samples-fits-the-window",
            Self::RollingValuesAreNotAStruct => "rolling-values-are-not-a-struct",
            Self::QuoteCharDiffers => "quote-char-differs",
            Self::RowCountIsUnsigned => "row-count-is-unsigned",
            Self::SizeInRowsFitsTheIndex => "size-in-rows-fits-the-index",
            Self::CompressionLevelFitsTheCompression => "compression-level-fits-the-compression",
            Self::DataPageSizeIsUnsigned => "data-page-size-is-unsigned",
            Self::MetadataKeepsArrowSchema => "metadata-keeps-arrow-schema",
            Self::MetadataKeysAreNamedOnce => "metadata-keys-are-named-once",
            Self::ParquetStructHasAField => "parquet-struct-has-a-field",
            Self::CsvByteStandsApartFromValues => "csv-byte-stands-apart-from-values",
            Self::CsvColumnDtypeIsWritten => "csv-column-dtype-is-written",
            Self::ExternalCompressionLevelFitsTheCompression => {
                "external-compression-level-fits-the-compression"
            }
            Self::CsvTableHasAColumn => "csv-table-has-a-column",
            Self::CsvWriterByteIsOneByte => "csv-writer-byte-is-one-byte",
            Self::CsvWriterQuoteCharDiffers => "csv-writer-quote-char-differs",
            Self::CumulativeEvalBodyIsScalar => "cumulative-eval-body-is-scalar",
            Self::CumulativeEvalBodyKeepsItsDtype => "cumulative-eval-body-keeps-its-dtype",
            Self::CumulativeEvalBodyReadsNoColumnInAGroup => {
                "cumulative-eval-body-reads-no-column-in-a-group"
            }
            Self::CumulativeEvalFollowsNoScalarInAGroup => {
                "cumulative-eval-follows-no-scalar-in-a-group"
            }
            Self::FieldStandsInAStructBody => "field-stands-in-a-struct-body",
            Self::FieldStandsInNoElementBody => "field-stands-in-no-element-body",
            Self::StructBodyFollowsNoFieldOfOneValueInAGroup => {
                "struct-body-follows-no-field-of-one-value-in-a-group"
            }
            Self::StructBodyKeepsItsDtypeOverNoGroup => "struct-body-keeps-its-dtype-over-no-group",
            Self::StructBodyMeetsTheRows => "struct-body-meets-the-rows",
            Self::StructOfOneValueTakesOperatorsInAGroup => {
                "struct-of-one-value-takes-operators-in-a-group"
            }
            Self::LiteralStructInAGroupTakesLiterals => "literal-struct-in-a-group-takes-literals",
            Self::CumulativeEvalMinSamplesIsUnsigned => "cumulative-eval-min-samples-is-unsigned",
            Self::CumulativeEvalWindowReadsNoColumn => "cumulative-eval-window-reads-no-column",
            Self::ExtensionFitsTheCompression => "extension-fits-the-compression",
            Self::FloatPrecisionFits => "float-precision-fits",
            Self::LineTerminatorEndsARow => "line-terminator-ends-a-row",
            Self::NullValueNeedsNoQuotes => "null-value-needs-no-quotes",
            Self::ScientificDecimalCommaNeedsAPrecision => {
                "scientific-decimal-comma-needs-a-precision"
            }
            Self::TemporalFormatNeedsNoQuotes => "temporal-format-needs-no-quotes",
            Self::RowIndexNameIsNoLineColumn => "row-index-name-is-no-line-column",
            Self::RowIndexNameIsNoSchemaColumn => "row-index-name-is-no-schema-column",
            Self::RowIndexOffsetFitsTheIndex => "row-index-offset-fits-the-index",
            Self::SampleTakesNOrAFraction => "sample-takes-n-or-a-fraction",
            Self::SchemaColumnsAreInTheTable => "schema-columns-are-in-the-table",
            Self::SchemaColumnsAreNamedOnce => "schema-columns-are-named-once",
            Self::SeedIsUnsigned => "seed-is-unsigned",
            Self::ShiftFillMeetsTheShiftedDtype => "shift-fill-meets-the-shifted-dtype",
            Self::CategoriesAreTheSame => "categories-are-the-same",
            Self::EnumLiteralIsACategory => "enum-literal-is-a-category",
            Self::EnumFillTakesNoStringLiteral => "enum-fill-takes-no-string-literal",
            Self::StrptimeDtypeIsATime => "strptime-dtype-is-a-time",
            Self::StructArithmeticNeedsNumbers => "struct-arithmetic-needs-numbers",
            Self::StructIsFilledForwardOrBackward => "struct-is-filled-forward-or-backward",
            Self::TableColumnsAreInTheSchema => "table-columns-are-in-the-schema",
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
            Self::ExcludeFollowsASelection => "exclude-follows-a-selection",
            Self::ExplodeTakesAColumn => "explode-takes-a-column",
            Self::UnpivotValuesShareADtype => "unpivot-values-share-a-dtype",
            Self::UpdateColumnsShareADtype => "update-columns-share-a-dtype",
            Self::UpdateKeyNamesAreNotRepeated => "update-key-names-are-not-repeated",
            Self::UpdateKeysArePaired => "update-keys-are-paired",
            Self::ValuesMeetInCount => "values-meet-in-count",
            Self::WeekMaskHasABusinessDay => "week-mask-has-a-business-day",
            Self::WeekMaskIsSevenFlags => "week-mask-is-seven-flags",
            Self::WeekdayStartNeedsADate => "weekday-start-needs-a-date",
            Self::WindowInputIsNotCounted => "window-input-is-not-counted",
            Self::WindowInputIsNotWidened => "window-input-is-not-widened",
            Self::WindowIndexIsAColumn => "window-index-is-a-column",
            Self::WindowIndexIsADateOrInteger => "window-index-is-a-date-or-integer",
            Self::WindowKeyGivesEachRowAValue => "window-key-gives-each-row-a-value",
            Self::WrittenNamesAreDistinct => "written-names-are-distinct",
            Self::ZfillWidthFits => "zfill-width-fits",
            Self::StructKeyIsNotFilledWithANumber => "struct-key-is-not-filled-with-a-number",
            Self::StructIsNoBoundOfALiteral => "struct-is-no-bound-of-a-literal",
            Self::MomentIsNotShiftedInAnOpenNumber => "moment-is-not-shifted-in-an-open-number",
            Self::OpenNumberFloorDivisorBecomesNumeric => {
                "open-number-floor-divisor-becomes-numeric"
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
