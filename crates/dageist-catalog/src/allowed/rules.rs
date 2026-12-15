//! The rules Polars does not hold, which the tables name.
//!
//! The tables record what Polars accepts, by running it. Some mistakes are not
//! found by running Polars on a few rows, or not by the table of the place
//! alone, so dageist holds them as named rules beside the catalogue. A line of
//! the context table says which rules govern it. the editor
//! applies a rule that forbids an entry before it reads the tables, so that the
//! rule's words explain the refusal, and the rules of how a chain ends to what
//! the tables say the chain gives. An end rule never stops an entry from
//! standing, since more links may follow it; it only says whether the chain
//! may end there.

use dageist_engine_contract::{Dtype, Rule};

use super::context::{Context, Nested, Outer};
use super::dtype::{Representative, ResultDtype};
use super::table::{Shape, dtype_name};
use crate::call::Constant;
use crate::parsing::{
    forbids_base, forbids_nanoseconds_without_a_year, forbids_scale, has_an_offset,
};
use crate::{Decay, Reading, alpha_of};

/// What the rule says, as the reason a step that breaks it is refused.
#[must_use]
pub const fn rule_statement(rule: Rule) -> &'static str {
    match rule {
        Rule::PivotAggregateGivesOneValue => {
            "A `pivot` aggregate must be one value per group. Use an aggregation such as `sum` or `first`."
        }
        Rule::ConditionPredicateIsBoolean => {
            "The predicate of `when` must be `Boolean`. Cast it to `Boolean`, or compare it with a value."
        }
        // Polars reads them as constants when it builds the expression, a difference within the
        // integer range among them: it refuses a column, a float literal without an integer dtype, a
        // String or a null, saying that the offset or the length must be a constant integer, and
        // panics where one applies another operator, or is a difference beyond the integer range.
        Rule::ArrayCutIsOfAConstant => {
            "`n`, `offset` and `length` of `arr.head`, `arr.tail` and `arr.slice` with `as_array=True` must be integer constants: an integer literal, a literal with an integer dtype, a cast of one to an integer dtype, or a difference of them. Write the number, or set `as_array=False`."
        }
        // Polars refuses an integer literal index out of bounds at schema resolution, as get(3) and
        // get(-4) of an Array of width 3.
        Rule::ArrayPlaceIsInTheWidth => {
            "`index` of `arr.get` must be within the width of the `Array`. Use an index within it, or set `null_on_oob=True`."
        }
        // Polars gives the inner dtype at schema resolution and the integers it stores the values
        // as at execution.
        Rule::ArrayCutKeepsItsDtype => {
            "`arr.head`, `arr.tail` and `arr.slice` with `as_array=True` do not take an `Array` of `Date`, `Datetime`, `Duration`, `Time` or `Decimal`. Set `as_array=False`, or cast the inner dtype."
        }
        // Polars panics at execution where it unwraps the failed cast of the Struct to an integer.
        Rule::PlaceIsNotAStruct => {
            "`list.get` and `arr.get` do not take a `Struct` as `index`. Give a field as `index`, as `struct.field(\"i\")` does, or an integer column."
        }
        // Polars refuses arithmetic of two widths, is_in of one width in another and arr.dot of two
        // widths at schema resolution, whatever the rows, in the in-memory and the streaming
        // engine; it refuses list.concat of two widths at execution only, and accepts it on a table
        // with no rows, which the rule refuses as well. An Array of nulls given to list.concat as
        // other takes any width, and the Array it follows does not. Polars gives a List where it
        // fills one width with another, or where the values of a condition have two widths.
        Rule::ArraysMeetAtOneWidth => {
            "The `Array` operands of a method that gives an `Array`, of `is_in`, `list.concat` and `arr.dot`, and the `Array` values of `then` and `otherwise` must have one known width; an `Array(Null)` given to `list.concat` may have any. Cast them to `List`, or slice them to one width with `arr.slice(..., as_array=True)`."
        }
        // The tables are measured on these inner dtypes only. Polars is not asked of another, which
        // it may panic on.
        Rule::ElementDtypeIsMeasured => {
            "This method takes `List` or `Array` of integers, floats, `String`, `Boolean`, `Date` or `Datetime` only. Cast the inner dtype to one of them."
        }
        Rule::ElementOnlyInPivotAggregate => {
            "`pl.element()` is allowed only in a `pivot` aggregate. Read a column with `pl.col` elsewhere."
        }
        // Python refuses none, several, or one out of range before Polars is asked, and converts
        // the one given to `alpha`.
        Rule::EwmDecayIsValid => {
            "`ewm_mean`, `ewm_std`, `ewm_sum` and `ewm_var` take exactly one of `com >= 0`, `span >= 1`, `half_life > 0` and `0 < alpha <= 1`. Set one and remove the others."
        }
        // Polars refuses a key of one value beside many, of many beside one, and of none beside any
        // as of another length, in the in-memory and the streaming engine, whether the table has
        // rows or not, and takes a key of the expression's length. A key whose length depends on
        // the data, not known to equal the expression's, is refused too.
        Rule::EwmKeyMatchesTheValues => {
            "`by` of `ewm_mean_by` and `ewm_sum_by` must be as long as the expression it follows. Use a column of the same table, or an expression of the same length."
        }
        // Polars refuses a name that is not a field, as one renamed or dropped before.
        Rule::FieldIsOfTheStruct => {
            "`struct.field` and `struct.drop` must name a field of the `Struct`. Name one of its fields, or set `strict=False` on `struct.drop`."
        }
        // Polars refuses another number of names, and two fields of one name.
        Rule::FieldNamesFitTheStruct => {
            "`struct.rename_fields` and `arr.to_struct` take one name per field, and the fields of a `Struct` must have distinct names. Give one distinct name per field."
        }
        // Polars refuses several columns as ambiguous and none as empty. Beside another predicate
        // each column the expression expands to is a predicate of its own, which Polars takes.
        Rule::OneColumnIsNeeded => {
            "The only predicate of a `filter` must give one column, which `struct.unnest` of a `Struct` of zero or several fields, and `struct.field` of several names, do not. Read one field with `struct.field`."
        }
        // Polars refuses two expressions that write one name.
        Rule::WrittenNamesAreDistinct => {
            "The output columns of `select` and `with_columns` must have distinct names, the fields that `struct.unnest` and `struct.field` write included. Rename one with `alias`."
        }
        // Polars refuses an alias anywhere in a join key at schema resolution, whether the table
        // has rows or not, with "'alias' is not allowed in a join key, use 'with_columns' first";
        // Python builds `row_index`, `ones` and `zeros` with an alias.
        Rule::AliasIsNoJoinKey => {
            "A join key must not hold `alias`, nor `pl.row_index`, `pl.ones` or `pl.zeros`, which add one. Add the column with `with_columns` in a step before the join, or rename it with a `name` method."
        }
        // Polars keeps the name of the first column the expression reads, and refuses one that
        // reads none, such as a literal, `pl.len()` or an `int_range` of literals, with
        // "`name.keep_name` expected at least one column name", whether the table has rows or not.
        Rule::NameKeepNeedsAColumn => {
            "`name.keep` must follow an expression that reads a column. Read a column in it, or name it with `alias`."
        }
        // Polars refuses another index with "cannot get the n-th column when schema has m columns",
        // whether the table has rows or not; `strict=False` leaves out the indices the table does
        // not hold.
        Rule::ColumnPlaceIsInTheTable => {
            "`nth` takes indices `-n <= i < n` for a table of `n` columns, and `first` and `last` need a column. Use an index the table holds, or set `strict=False`."
        }
        // Python has no one or zero of Date, Datetime, Duration, Time, Null, Binary, Categorical,
        // Enum or Struct and refuses it with "invalid dtype" before Polars is asked, whatever the
        // rows; it fills a List or an Array of such an inner dtype with nulls.
        Rule::OneOrZeroFitsTheDtype => {
            "`dtype` of `ones` and `zeros` must be an integer, float, `Boolean`, `String`, `Decimal`, `List` or `Array` dtype. Set `dtype` to one of them."
        }
        // Polars takes `first()` and `nth(0)`, `strict` set or not, as it takes `pl.element()`, and
        // refuses every other form of `first`, `last` and `nth`, a name given to `first` or `last`,
        // and `nth` of another index, of several indices or of none, whether the table has rows or
        // not.
        Rule::PivotAggregateReadsNoColumn => {
            "A `pivot` aggregate reads its values with `pl.element()`, `first()` or `nth(0)` only. Replace the column with `pl.element()`."
        }
        Rule::FilterPredicateIsBoolean => {
            "A `filter` predicate must be `Boolean`. Cast it to `Boolean`, or compare it with a value."
        }
        // Polars refuses list.gather and arr.dot of it at schema resolution, as a scalar where a
        // List of integers or an Array is expected ("indices must be a list of integers, not a flat
        // dyn int", "arr.dot expects Array inputs, got dyn int"), and list.concat of it at
        // execution, as a value with no supertype with the Array, even on a table with no rows, as
        // it resolves the schema as a List of an unknown dtype; all whatever the values, in the
        // in-memory and the streaming engine.
        Rule::FlatNumberIsNoList => {
            "`indices` of `list.gather`, `other` of `arr.dot` and `list.concat` beside an `Array` take no integer or float literal without an explicit dtype, nor an expression of such literals. Give a list literal or a column."
        }
        Rule::OverlappingIsNotLeftmost => {
            "`extract_many` and `find_many` are not asked for matches that overlap and for the match that starts first together: Python refuses the two flags set, with \"can not match overlapping patterns when leftmost == True\", before it asks Polars, whatever the texts and the rows"
        }
        Rule::ReplacementListMeetsThePatterns => {
            "what `replace_many` replaces by, where it and the texts it replaces are both lists typed in, is one text or as many as the texts it replaces: Polars refuses any other length when the step runs, with \"can't broadcast Series\", on a table with rows or none, in both its engines, and meets the lengths before it looks for a null. A null list typed in as either gives nulls before that, whatever the other holds, which the rule does not refuse. The rule reads only lists typed in: where either list is an expression, whether the lengths fit is what the list it gives decides, which the rows decide for an expression of the table's columns and is the same on every table for one such as a list typed in taken as its first value, so the walk refuses no such pair and leaves it to Polars, which refuses it when the step runs if the lists do not fit"
        }
        Rule::ReplacementListsHoldNoNull => {
            "where `replace_many` is given two lists typed in, no text among either holds a null once their lengths fit. Polars refuses a null among the texts it replaces, and one among what replaces them, with \"'patterns'/'replace_with' should not have nulls\", whatever the texts and the rows, in both its engines. It takes the one null of a list of replacements beside a list typed in of no texts to replace, which is broadcast to nothing, and it gives nulls where either list is a null list typed in, whatever the other holds, which the rule does not refuse. The rule reads only lists typed in: where either list is an expression, whether it is a null list or a null stands in it is what the list it gives decides, which the rows decide for an expression of the table's columns and is the same on every table for one such as a list typed in taken as its first value, so the walk refuses no such pair and leaves it to Polars, which refuses it when the step runs if a null stands among the texts"
        }
        // Polars folds such a call into a literal named by an alias, which a join key may not hold.
        Rule::FoldedFunctionIsNoJoinKey => {
            "A join key must not hold `pl.datetime` or `pl.duration` of literals only. Read a column in one of its arguments, or add the column with `with_columns` in a step before the join."
        }
        // Polars' streaming engine plans such a `group_by` from a table pruned to no column and
        // sizes the window from it: with the window in an aggregation or a `having` predicate and
        // more groups than rows it reads out of bounds and the process ends with a segmentation
        // fault, and with the window as a key it gives the window's value once and uninitialized
        // memory for the rest (Python Polars 2.2.0). The engine asks Polars' own expression
        // analysis, against the table the step reads, whether each key, predicate and aggregation
        // reads a column and whether each key is one value.
        Rule::GroupWindowReadsTheTable => {
            "A `group_by` whose keys, `having` predicates and aggregations read no column takes a window function (`over`) only where every key is one value. Use a key or an aggregation that reads a column."
        }
        // Where no key reads the table (a column, a selector, `pl.len()`, a window function or a
        // rolling window over its rows, or a field of a `Struct`) and a key is not one value (such
        // as `int_range`, `repeat` or `linear_space`), Polars' streaming engine sizes the groups
        // from a column of a table pruned to no column and panics on
        // `input_schema.get_at_index(0).unwrap()`
        // (`crates/polars-stream/src/physical_plan/lower_group_by.rs:1244`, Python Polars 2.2.0)
        // where the finish reads no column either, as `len` does; `agg` with an aggregation of a
        // column, of a literal or with none is planned without the panic.
        // The engine asks Polars' own expression analysis of each key, against the table the step
        // reads, whether it reads the table and whether it is one value; a key Polars cannot
        // resolve is not one value. A window function among the keys is
        // `group-window-reads-the-table`'s.
        Rule::GroupKeysDependOnTheTable => {
            "A `group_by` finished by `len` needs a key that reads the table, or keys of one value each. Use a key that reads a column, or add the values in a step before the `group_by`."
        }
        // A key is named by the column it reads or its `alias`, an aggregation likewise; Polars
        // refuses two of one name, as a key and an aggregation of the same column are.
        Rule::GroupedNamesAreDistinct => {
            "The output columns of `group_by` must have distinct names, keys and aggregations together. Rename one with `alias`."
        }
        // The values of the group are a `List`, which Polars cannot cast to `Boolean` at execution.
        Rule::HavingGivesOneValue => {
            "A `having` predicate must be one value per group. Use an aggregation such as `sum`, `first` or `all`."
        }
        // Polars casts a sole predicate to `Boolean` at execution: an integer, a float, a `Decimal`
        // or null; it refuses `String`, `Date`, `List` and `Struct`. It combines several predicates
        // as `filter` does, which needs `Boolean`.
        Rule::HavingCastsToBoolean => {
            "A `having` predicate must be `Boolean`, or an integer, a float, a `Decimal` or null when it is the only predicate. Cast it to `Boolean`, or compare it with a value."
        }
        Rule::HolidaysAreAListOfDates => {
            "the holidays a business-day call is given are a list of dates, an expression of the dtype `List(Date)`: Polars refuses an expression of any other dtype when it works out the schema, with `dtype of holidays list must be List(Date)`, whatever the rows, in both its engines, on a table with rows or none, and whatever the receiver is: a number typed without a dtype, a null, a date or a moment, a list of numbers, of texts, of moments or of lists, an array and a struct, and a list typed in without elements, which is a list of nulls; a list of dates typed in, a column of lists of dates and a null given the dtype of a list of dates are read, and the rows may still refuse a null among the dates"
        }
        // Polars deprecates other nested as deeply as the expression, as a column of its own dtype
        // is, as ambiguous (pola-rs/polars#22149), and panics on one value looked up in another.
        Rule::IsInTakesAList => {
            "`other` of `is_in` must be a `List` or `Array` one level deeper than the expression. Implode it, or give a list literal."
        }
        // Polars refuses the repeated pair; a name repeated on one side, paired with keys of
        // distinct names, is taken.
        Rule::JoinKeyNamesAreNotRepeated => {
            "A join must not pair the same two key names twice. Remove the repeated pair, or add a renamed column with `with_columns` in a step before the join."
        }
        // Polars refuses a key whose length depends on the data, as `head`, `filter` and
        // `drop_nulls` give, as of another length.
        Rule::KeptOrderNeedsKeysOfTheRows => {
            "With `maintain_order=True`, a `group_by` key must be one value or as long as the table. Use a column, or set `maintain_order=False`."
        }
        // Python refuses a list of another length and a null in it before Polars is asked, for
        // `reverse` of `top_k_by`, `bottom_k_by` and the steps `top_k` and `bottom_k`, and
        // `descending` and `nulls_last` of `arg_sort_by`, `sort_by` and the step `sort`, in the
        // in-memory and the streaming engine, whether the table has rows or not.
        Rule::KeyFlagsAreOneForEachKey => {
            "`descending`, `nulls_last` and `reverse` must each be one Boolean, or a list of one Boolean per key with no null. Give one per key, or a single Boolean."
        }
        Rule::UniqueKeysAreNotEmpty => {
            "the keys that the step `unique` compares the rows by, where they are given as a list, are at least one: Polars refuses a list of none with `at least one key is required in a group_by operation` when it collects the rows, whatever they are, in both its engines, on a table with rows or none, and its streaming engine panics on it where `keep` is `any`, its default, or `first`, in either order of the rows, where it gives the error the in-memory engine does for `last` and `none`; leave `subset` out to compare the rows by every column"
        }
        Rule::UniqueKeyIsNotABareValue => {
            "a key of the step `unique` that is a number or a flag written alone is no column, selector or expression: Python refuses it with `cannot turn 'int' into selector` before it asks Polars, whatever the rows, in both its engines, on a table with rows or none, where it reads a text as the name of a column and a literal given a dtype as an expression; give the number or the flag a dtype, as `pl.lit(1, dtype=pl.Int64)` does, or key the rows by a column"
        }
        Rule::FillNullTakesAValueOrAStrategy => {
            "`fill_null` is given a value or a strategy, and not both and not neither: Python refuses both with `cannot specify both `value` and `strategy``, and neither with `must specify either a fill `value` or `strategy``, before it asks Polars, whatever the rows, in both its engines, on a table with rows or none, in the method of an expression and in the step alike; a `limit` given alone is neither"
        }
        Rule::FillNullLimitNeedsADirection => {
            "a `limit` of `fill_null` is given beside the strategy `forward` or `backward` and no other: Python refuses it beside any other strategy, and beside a value, with `can only specify `limit` when strategy is set to 'backward' or 'forward'`, before it asks Polars, whatever the rows, in both its engines, on a table with rows or none, in the method of an expression and in the step alike"
        }
        // Python refuses both and neither before Polars is asked, whatever the rows, in the
        // in-memory and the streaming engine, whether the table has rows or not; signed=None is not
        // set, so signed=None beside a dtype is a call of the dtype alone.
        Rule::ReinterpretTakesSignedOrADtype => {
            "`reinterpret` takes exactly one of `signed` and `dtype`. Set one and remove the other."
        }
        // Polars keeps such a literal in a dynamic dtype, and refuses it at schema resolution with
        // dtype and at execution with signed, in the in-memory and the streaming engine.
        Rule::OpenNumberIsNotReinterpreted => {
            "An integer or float literal, or an expression of such literals, followed by `reinterpret` must have an explicit dtype. Give it one, as `pl.lit(1, dtype=pl.Int64)` does, or use a column."
        }
        // Polars' development branch refuses these pairs at schema resolution, with "failed to
        // determine supertype" or "got invalid or ambiguous dtypes", except a Struct shifted with a
        // literal without an explicit dtype, an upcast it marks to raise an error in 3.0; Polars
        // 2.2.0 refuses no such pair at schema resolution, and at execution refuses some, panics on
        // some and gives a column for others. Binary, Categorical and Enum have a supertype with
        // String, Null and their own dtype only. A List, an Array or a Struct shifted with a value
        // of a class is left to the tables, which refuse a String fill_value as Polars does.
        Rule::ShiftFillMeetsTheShiftedDtype => {
            "`fill_value` of `shift` must have a supertype with the shifted dtype, which an integer or float literal without an explicit dtype lacks with a nested, `Binary`, `Categorical` or `Enum` dtype. Cast it to the shifted dtype, or remove it."
        }
        Rule::GatherIndicesAreWholeNumbers => {
            "the indices of the step `gather` are whole numbers: Polars refuses indices of any other dtype, a number with a fraction, a text, a flag, a date or a moment, a list, an array, a struct and the dtype Null included, with `gather` indices must have integer dtype when it plans the step, whatever the rows, in both its engines, on a table with rows or none; a list of whole numbers typed in is a series of 64-bit whole numbers, and a number of any whole-number dtype is taken; cast the indices to a whole-number dtype, or leave out a place that is none"
        }
        Rule::ExplodeTakesAColumn => {
            "the step `explode` is given at least one column, as `columns` or `more_columns`: Polars refuses a list of none with `no columns provided in explode` when it plans the step, whatever the rows, in both its engines, on a table with rows or none; name the columns to explode"
        }
        Rule::ExplodeTakesListsAndArrays => {
            "a column of the step `explode` is a list or an array: Polars refuses a column of any other dtype with `explode` operation not supported for the dtype once the table has a row, in both its engines, and takes it where the table has no row, which the rule refuses all the same; cast the column to a list first, or leave it out"
        }
        Rule::UnnestTakesStructs => {
            "a column of the step `unnest` is a struct: Polars refuses a column of any other dtype with `invalid dtype: expected 'Struct'` when it plans the step, whatever the rows, in both its engines, on a table with rows or none"
        }
        Rule::UnnestFieldsMeetNoColumn => {
            "the columns the step `unnest` gives are named once: a field of an unnested struct that meets the name of a column the step keeps, or of a field of another struct it unnests, or the same name once the separator is joined to it, makes a name twice; Polars plans the table with the name once and refuses it with `column with name has more than one occurrence` when it runs, whatever the rows, in both its engines, on a table with rows or none; a separator that tells the fields apart, or a rename of the column, removes it"
        }
        Rule::UnpivotValuesShareADtype => {
            "the columns the step `unpivot` turns into the one column of values have a dtype in common, however many they are: Polars finds it by taking the dtype of each column, in the order the step names them, with the dtype it found for the columns before it, from the dtype Null, so that a binary, a categorical or an enum has one with a text, with the dtype Null and with its own dtype, and with no other dtype, and none with another of the three, whether it is the first of the columns, one among them or the last: a text beside a binary gives the binary and a text beside a categorical or an enum gives the text, whatever columns came before the text, and a binary after a number, or a number after a binary, has none; Polars 2.2.0 and its development branch panic where they plan the step, whatever the rows, in both their engines, on a table with rows or none, where they mean to refuse it with `failed to determine supertype`; cast the columns to text first"
        }
        Rule::UnpivotNamesMeetNoColumn => {
            "the names the step `unpivot` gives the column of the names of the values and the column of the values, `variable` and `value` where it is given none, are two names and neither is a column of the table, whether the step reads the column as `on`, as `index` or leaves it out: Polars refuses a name that is one with `duplicate column name` when it plans the step, whatever the rows, in both its engines, on a table with rows or none"
        }
        // An aggregation beside a column, a method whose length depends on the data, such as `head`
        // or `filter`, or `explode` and `list.explode`, are refused unless an aggregation follows.
        // Polars plans `lower_bound` and `upper_bound` as literals and drops what they follow, so
        // they are no aggregation here. A literal is read as Polars reads it: a `Float16` or
        // `Boolean` literal, and a float that does not cast exactly, are kept.
        Rule::KeyIsElementwise => {
            "A join key, or the key of `over` in `agg` or `having`, must be elementwise, compare no column with null or a literal its dtype cannot hold, and `replace` with no column. Add the column with `with_columns` in a step before."
        }
        // Polars cannot replace a literal by values for each row, and refuses the map of one value
        // beside many as of another length. Of a literal: the parameters of `dt.replace` and `by`
        // of `str.splitn` and `str.split_exact` are refused the values of the group in `agg`, and
        // in `having` beside another value, and an aggregation in `having`; `by` of `sort_by` is
        // refused the values of the group where it stands alone in `agg`; `old` and `new` of
        // `replace` and `replace_strict` are refused the values of the group and an aggregation
        // everywhere; `default` of `replace_strict` and `value` of `str.replace` and
        // `str.replace_all` are refused the values of the group in `agg`, and in `having` beside
        // another value, and an aggregation everywhere. An aggregation that follows the method
        // lifts the refusal, except for `old` and `new`.
        Rule::LiteralBesideValuesInAGroup => {
            "In `agg`, `having` or a `pivot` aggregate, `dt.replace`, `str.splitn`, `str.split_exact`, `sort_by`, `str.replace`, `str.replace_all`, `replace` and `replace_strict` of a literal may be refused values read from the group. Use a column."
        }
        // Polars builds the set to look in as a Series of the dynamic dtype, which it cannot build,
        // and panics, where the expression is made of literals; the literals fall back to Int32,
        // beside which another integer dtype is refused, or panics where group_by or over evaluates
        // it in the in-memory engine. A repeat of such a literal, and the calls that keep a list,
        // are such a list too.
        Rule::LookupListIsTyped => {
            "A list of integer or float literals without an explicit dtype given to `is_in` must have one where the expression is a literal or an integer other than `Int32`. Give the list a dtype, or cast the column to `Int32`."
        }
        Rule::SampleTakesNOrAFraction => {
            "`sample` is given `n` or a `fraction`, and not both: Python refuses both with `cannot specify both `n` and `fraction`` before it asks Polars, whatever the values, the receiver, the table and the engine, on a table with rows or none, even where both are 0, in the method of an expression and in the method of a list alike; a call given neither takes one value, as `n` is 1 unless it is given; and a null typed in is given, as it is no `None` of Python's"
        }
        // Python passes the seed to Polars as UInt64 and refuses a negative literal before Polars
        // is asked, for hash, rank, rolling_rank, rolling_rank_by, sample, list.sample and shuffle,
        // whatever the values and the engine, whether the table has rows or not.
        Rule::SeedIsUnsigned => "`seed` must be an integer `>= 0`.",
        Rule::JsonPathIsValid => {
            "a JSON path typed in must be one Polars can compile, as `$.a` and `$[0]` are and `a`, an empty text and `$.` are not: Polars compiles the path before it reads a row and refuses one it cannot, whatever the values, on a table with rows or none, in both its engines; a text that is no JSON, or holds nothing at a path that compiles, gives a null where the rows are read"
        }
        // Polars has no bound of the dynamic dtype it keeps such a literal in, and refuses it at
        // schema resolution, whatever the values, in the in-memory and the streaming engine,
        // whether the table has rows or not.
        Rule::BoundNeedsADtype => {
            "An integer or float literal, or an expression of such literals, followed by `lower_bound` or `upper_bound` must have an explicit dtype. Give it one, as `pl.lit(1, dtype=pl.Int64)` does, or use a column."
        }
        // Polars divides it through a kernel that borrows the null as a Series of the dtype the
        // literal falls back to, and panics where that is Null, in the in-memory and the streaming
        // engine. A null given the dtype Null, or made of such nulls, is such a null too.
        Rule::OpenNumberIsNotFloorDividedByANull => {
            "An integer or float literal, or an expression of such literals, divided by a `Null` with `floordiv` or `truncdiv` must have an explicit dtype. Give it one, as `pl.lit(1, dtype=pl.Int64)` does, or give the null a dtype."
        }
        Rule::MomentIsNotShiftedInAnOpenNumber => {
            "a date, a moment, a length of time or a time of day may not be shifted with a fill that is a number typed without a dtype, or one that the calls that keep it open make of it: Polars plans the shift as the dtype of what it shifts and builds the fill as another, and its streaming engine panics where it reads the values it built, in some places and not in others, so the fill is required to have a dtype wherever the shift stands; give the fill a dtype, as `pl.lit(1, dtype=pl.Int64)` does, or leave the fill out"
        }
        // Polars reads the Struct as the bound of the literal through a kernel that borrows the
        // literal's Series from it, and panics, in the in-memory and the streaming engine, where
        // the literal is numeric; it refuses the clip of a String, Boolean or null literal.
        Rule::StructIsNoBoundOfALiteral => {
            "`clip` of a literal does not take a `Struct` as `lower_bound` or `upper_bound`. Clip a field with `struct.field`, or clip a column."
        }
        // Polars fills the `Struct` with a `Struct` of the number: its streaming engine panics
        // where the filled `Struct` is a `group_by` key, and Polars refuses the cast of the number
        // to a `String` field.
        Rule::StructKeyIsNotFilledWithANumber => {
            "An integer or float literal without an explicit dtype, or an expression of such literals, given as `value` of `fill_null` on a `Struct` `group_by` key must have an explicit dtype. Give it one, as `pl.lit(1, dtype=pl.Int64)` does."
        }
        Rule::DecimalScaleIsInRange => {
            "the scale `to_decimal` is given is a whole number from nothing to 38, the digits of the decimal it makes: Python cannot pass a scale below nothing on as the unsigned whole number Polars asks for and refuses it before asking Polars, and Polars refuses a scale above the 38 digits of the decimal it makes, whatever the text, in both its engines, on a table with rows or none"
        }
        Rule::IntegerBaseFitsThirtyTwoBits => {
            "the base `to_integer` is given, where it is typed in, is a whole number that an unsigned whole number of 32 bits holds, from nothing to 4294967295: Polars casts it to one, strictly, and refuses a base below nothing or past that, whatever the text, in both its engines, on a table with rows or none; a base that is no base of a number, as 0, 1 and one above 36 are, it refuses only where it reads a text, which the rows decide"
        }
        Rule::StrptimeDtypeIsATime => {
            "the dtype `strptime` is given is `Date`, `Datetime` or `Time`: Python reads it to choose the method it calls and refuses any other before it asks Polars, whatever the text, saying that `dtype` must be of type {Date, Datetime, Time}"
        }
        Rule::TimeFormatIsReadable => {
            "the format given to a method that reads text as a date or a moment, where it is exact, is one Polars can compile: it refuses a format with the hours or the minutes without the other, with the seconds and no hours, or with a 12-hour clock without a meridiem or a meridiem without a 12-hour clock, whatever the text, in both its engines, on a table with rows or none; it compiles no such format for a time of day, nor for a method that is not exact, which reads the text the rows hold"
        }
        Rule::DurationIsValid => "a duration typed in must be a duration string Polars reads",
        // Polars reads y as numeric and overflows its stack at execution where a row of the Struct
        // holds a value, which ends the process in the in-memory and the streaming engine, whatever
        // the fields; it panics where it unwraps the cast of a Struct given as x. A table with no
        // rows, and a Struct that is null in every row, give an empty result, which the rule
        // refuses as well.
        Rule::AngleIsNotOfAStruct => {
            "`arctan2` does not take a `Struct` as `y` or `x`. Apply it to a field, as `struct.field(\"a\")` does, or to another column."
        }
        // Polars refuses Datetime or Duration of two time units, Decimal of two precisions, and a
        // literal without an explicit dtype beside another dtype at schema resolution, in the
        // in-memory and the streaming engine, whatever the values, whether the table has rows or
        // not. Arrays of two widths are joined into one as wide as both; the tables judge the other
        // dtypes.
        Rule::ConcatArrMeetsOneDtype => {
            "The expressions of `concat_arr` must have one inner dtype, time unit and `Decimal` precision, and a literal without an explicit dtype stands only beside such literals, all integers or all floats. Cast them to one dtype."
        }
        Rule::FormatPlacesAreTheArguments => {
            "the template `format` writes holds one `{}` place for each expression it is given, writes a brace as itself by doubling it, and holds no other place: Polars refuses a place for which no expression is given, an expression for which there is no place, and a brace that opens or closes nothing, when the call is built, in both its engines, whatever the values, on a table with rows or none, and the numbered, named and specified places that it also reads are not offered"
        }
        // Polars appends two columns of one dtype and refuses two dtypes, as an integer beside a
        // float, Datetime of two time units, or a literal without an explicit dtype beside any
        // dtype, in the in-memory and the streaming engine, whatever the values; upcast=True casts
        // both to their supertype.
        Rule::AppendWithoutUpcastMeetsOneDtype => {
            "The expression and `other` of `append` with `upcast=False` must have one dtype. Cast them to one dtype, or set `upcast=True`."
        }
        // Polars has no kernel for the other inner dtypes and panics at execution, on a thread its
        // streaming executor may not recover from. The kernel of the list.set_* methods has no
        // implementation for Struct, nor for Null beside Null, List or Array.
        Rule::ElementDtypeIsImplemented => {
            "On an `Array`, `arr.min`, `arr.max` and `reverse` need an integer or float inner dtype; `list.mean` takes no `List(Float16)`; and `list.set_union` and the other set methods take no inner dtypes with a `Struct` supertype, nor `Null` beside `Null`, `List` or `Array`. Cast the inner dtype."
        }
        Rule::TimeZoneIsValid => {
            "a time zone must be one Polars reads: a name of the time zone database or a fixed offset, and not, for the moment a method of text reads by a format that holds no offset, the selector `*`, which stands for every zone in a dtype and is no zone a moment is made in. Where the format is given, Polars refuses it, in both its engines, whatever the text, on a table with rows or none. Where it infers the format it refuses it as soon as it reads a row, but for a call that is not strict, whose moments are all null: in both engines for `earliest` and `latest` and in the in-memory engine for `raise` and `null`, whose streaming engine refuses them, and for a table with no rows, which both give an empty column. The walk refuses it there too, as a moment of no zone gives nothing a later step can read"
        }
        // Python builds the list as the one value of a Series of that dtype and refuses a scalar
        // dtype, such as Int64 or String, before Polars is asked, whatever the elements, in the
        // in-memory and the streaming engine, whether the table has rows or not.
        Rule::TypedListIsGivenAListDtype => {
            "The dtype of a list literal must be a `List` dtype or `Null`. Set it to a `List` of the inner dtype, or remove it."
        }
        // Python's Series constructor refuses a float for an integer dtype, a string for a numeric
        // or Boolean dtype, an integer or a Boolean for String, and strings beside integers or
        // Booleans for Date, Datetime or Time, whatever the value, in the in-memory and the
        // streaming engine, whether the table has rows or not. A value of a fitting dtype, one too
        // wide or a string that is no date, is for the value to decide. Python reads a string for
        // Duration as a null, silently, which the rule refuses, stricter than Python there.
        Rule::TypedListElementsFitTheirDtype => {
            "The elements of a list literal with a `List` dtype must fit its inner dtype, and for `Date`, `Datetime` or `Time` be all strings or hold no string. Correct the elements, or set another inner dtype."
        }
        // Python's Series constructor types the list by its first element that is not null, reads
        // an integer or a Boolean after a float and a Boolean after an integer, and refuses any
        // other later element, and any element of another dtype beside a null, whatever the values,
        // in the in-memory and the streaming engine, whether the table has rows or not. An empty
        // list, or one of nulls, is List(Null).
        Rule::TypedListMeetsOneDtype => {
            "The elements of a list literal without an explicit dtype must have one dtype; with no null, integers or Booleans may follow a float, and Booleans an integer. Give the list a `List` dtype that fits every element."
        }
        // Polars 2.2.0 accepts them and builds a Struct whose dtype and Series hold two fields of
        // one name, and refuses the same names for a Struct made of columns or renamed.
        Rule::ToStructNamesAreDistinct => {
            "`fields` of `list.to_struct` and `arr.to_struct` must hold distinct names. Give each field a distinct name."
        }
        // Polars refuses abs, neg, sign, clip and pow of a Struct whatever its fields, the
        // arithmetic operators of a Struct with a String, Date, Datetime or Time field beside a
        // numeric or Boolean operand, and every operator of a Struct and a List after it, whatever
        // the fields and the values. It applies an operator field by field beside a Struct, and
        // beside another operand irregularly, which the rule leaves to the tables.
        Rule::StructArithmeticNeedsNumbers => {
            "`abs`, `neg`, `sign`, `clip` and `pow` take no `Struct`, and `+`, `-`, `*`, `/`, `//`, `%` and `truncdiv` take no `List` after a `Struct`, nor a numeric or `Boolean` operand beside a `Struct` with a `String`, `Date`, `Datetime` or `Time` field. Apply the operation to a field with `struct.field`."
        }
        // Polars refuses min, max, mean, zero and one where the Struct holds a null, as the missing
        // cells of a pivot do, and leaves the Struct as it is where it holds no null.
        Rule::StructIsFilledForwardOrBackward => {
            "`strategy` of `fill_null` on a `Struct` must be `forward` or `backward`. Set `strategy` to one of them, or give a `value`."
        }
        // An expression whose length depends on the data, such as `head` or `unique`, matches
        // neither the table's length nor another length it is not known to equal. Polars' in-memory
        // engine broadcasts one value to `new` and `default`, not they to it, and refuses them as
        // of another length; its streaming engine, which a step runs on, takes a `default` as long
        // as the table beside one value, which the rule refuses in both.
        Rule::ValuesMeetInCount => {
            "Operands must be one value or as long as one another, and `new` and `default` of `replace` and `replace_strict` one value where the expression is one. Use an aggregation such as `first`."
        }
        Rule::WeekMaskIsSevenFlags => {
            "a week mask is seven flags, Monday first, each true or false: Python reads a sequence of booleans of that length and refuses another length, with `expected a sequence of length 7`, and a flag that is unset, with `'None' is not an instance of 'bool'`, before it asks Polars, whatever the dates, in both its engines, on a table with rows or none"
        }
        Rule::WeekMaskHasABusinessDay => {
            "a week mask has a day that counts: Polars refuses a mask of seven days that are all off when it collects the rows, not when it works out the schema, with \"`week_mask` must have at least one business day\", whatever the dates, in both its engines, on a table with rows or none"
        }
        // One value that a method took of one value is not as long as the group either. A rank of
        // the group's rows by such a value is refused whatever `mapping_strategy` is, as the
        // ranking needs a key as long as the group.
        Rule::WindowInputIsNotCounted => {
            "The expression before `over` must be as long as its group. Use an elementwise expression, or set `mapping_strategy` to `join` or `explode`."
        }
        // Polars refuses the length of the window's output. Only `year` to `microsecond` of
        // `dt.replace` widen one value so; another method of one value given a column is met with
        // each row in a window.
        Rule::WindowInputIsNotWidened => {
            "The expression before `over` must not hold `dt.replace` of one value given one of `year` to `microsecond` as long as the table. Give each one value, or apply `dt.replace` to a column."
        }
        Rule::MomentsShareAZone => {
            "moments that are compared, subtracted, filled, bound by one another, met by the least, the greatest, the sum, the mean or the first that is not null of several expressions, gathered into a list or an array, the two expressions of a rolling correlation or covariance, or given as the values of a condition or as a replacement's new values and default, must be in one time zone: Polars finds no dtype that two zones have in common, and fails where a shift is filled with a moment of another zone"
        }
        // Polars reads the parameter as one value, and cannot tell before execution that a value a
        // method such as `head` selects is one; an aggregation it can tell is one.
        Rule::ParameterTakesOneValue => {
            "The parameter must be one value, and not one selected by a method such as `head`, `filter` or `unique`. Write a literal, or an aggregation such as `sum` or `first`."
        }
        Rule::PatternIsValid => "a pattern must be a valid regular expression",
        Rule::NanosecondMomentIsHeld => {
            "a moment made in nanoseconds of parts typed in must be one that nanoseconds hold, from 1677-09-21 00:12:43.145224192 to 2262-04-11 23:47:16.854775807, and of no part that the rows decide: Polars converts the parts with chrono and unwraps the conversion of a moment that an i64 of nanoseconds does not hold, and panics on it when it runs the rows, in every build"
        }
        Rule::NanosecondMomentHasAYear => {
            "a moment that text is read as in nanoseconds must be read by a format that holds a year, where Polars reads the format with its own parser, which reads only the directives of the year, the month, the day and the clock and a fraction of 3, 6 or 9 digits: that parser starts every moment at the first of January of the year 1 and sets another year only for `%Y` and `%y`, and 64 bits of nanoseconds hold no moment of the year 1, so that for each text it reads, a build of Polars that checks overflow panics, and the release wraps the moment into another, in both its engines and whatever the rows; a format that Polars hands to chrono, as one with a fraction after a point or a day of the year, and a call that is not exact, make no such moment; give the format a year, or read the moment in microseconds or milliseconds"
        }
        Rule::ZfillWidthFits => {
            "a text is padded with zeros to no more than 65535 characters: Polars writes the zeros through a formatting width of 16 bits and panics where the padding, the width less the characters of the text, is wider, in every build, so that a text of enough characters padded to a width past 65535 is still written; the engine holds the width, which it can tell, and not the padding, which the texts of the rows decide, so that it refuses a width past 65535 that Polars could write, and a width that the rows decide is held to the same most where the call is built"
        }
        // Polars refuses a zero step, an interval <= 0, bounds the dtype does not hold, a negative
        // n of head, tail and limit, a negative length to slice a value by, a float n, offset or
        // length of them, gather_every with n=0, and a LazyFrame.slice whose offset + length
        // exceeds 2^63 - 1, the last row index it counts. It casts the n of extend_constant to
        // UInt64: an integer 0 <= n <= 2^64 - 1, a float -1 < n < 2^64, which it truncates, or a
        // string of such an integer, and no null; it refuses another in the in-memory engine and
        // panics on it in the streaming engine, whatever the values.
        Rule::RangeIsValid => {
            "Ranges need a non-zero `step`, `interval > 0` and bounds the dtype holds; `repeat`, `Expr.head`, `Expr.tail` and `Expr.limit` need integer `n >= 0`; `Expr.slice` an integer `offset` and integer `length >= 0`; `LazyFrame.slice` `offset + length <= 2^63 - 1`; `gather_every` a non-zero `n`; `extend_constant` `n` castable to `UInt64`. Correct the argument."
        }
        // Polars refuses the rows of a replacement given another length at execution.
        Rule::ReplacementValuesMatchInNumber => {
            "`new` of `replace` and `replace_strict` must be one value or as long as `old`, and `default` one value or as long as the expression. Give one value, or as many as `old` for `new` and as the expression for `default`."
        }
        // Polars refuses it for `rolling_sum`, `rolling_min`, `rolling_max`, `rolling_mean`,
        // `rolling_median`, `rolling_std`, `rolling_var`, `rolling_quantile` (whose `window_size`
        // is 2 where it is not set) and `rolling_rank`, and `rolling_corr` and `rolling_cov`, in
        // the in-memory engine, and in the streaming engine where the expression holds values;
        // where it holds none its streaming engine gives an empty result. `rolling_skew` and
        // `rolling_kurtosis` give null for it and are not refused.
        Rule::RollingMinSamplesFitsTheWindow => {
            "`min_samples` of `rolling_sum`, `rolling_min`, `rolling_max`, `rolling_mean`, `rolling_median`, `rolling_std`, `rolling_var`, `rolling_quantile`, `rolling_rank`, `rolling_corr` and `rolling_cov` must be `<= window_size`."
        }
        // Polars casts the `Struct` to numbers field by field and panics at execution, whatever the
        // window, the key and the fields, in the in-memory and the streaming engine.
        Rule::RollingValuesAreNotAStruct => {
            "`rolling_mean`, `rolling_median`, `rolling_quantile`, `rolling_std` and `rolling_var`, and their `_by` forms, do not take a `Struct`. Apply it to a field, as `struct.field(\"<name>\")` does, or to another column."
        }
        // Where the expression holds values, Polars refuses a key of one value beside many, of many
        // beside one, and of none beside any as of another length, in the in-memory and the
        // streaming engine, whether the table has rows or not. Where it holds none, on a table
        // without rows or after a `filter` that keeps none, Polars takes a key of any length, which
        // it does not read. A key whose length depends on the data, not known to equal the
        // expression's, is refused too.
        Rule::RollingKeyMatchesTheValues => {
            "`by` of a `rolling_*_by` method must be as long as the expression it follows. Use a column of the same table, or an expression of the same length."
        }
    }
}

/// The rules whose clause, the words that follow the statement in a refusal, is Polars' or
/// Python's own error and not dageist's words.
const CLAUSES_QUOTING_POLARS: &[Rule] = &[
    Rule::KeyFlagsAreOneForEachKey,
    Rule::RollingMinSamplesFitsTheWindow,
    Rule::EwmDecayIsValid,
    Rule::ColumnPlaceIsInTheTable,
    Rule::OneOrZeroFitsTheDtype,
    Rule::TypedListIsGivenAListDtype,
    Rule::TypedListMeetsOneDtype,
    Rule::ReinterpretTakesSignedOrADtype,
];

/// Whether the clause of a refusal by `rule`, the words that follow its statement, is Polars' or
/// Python's own error, quoted, and not dageist's own words of the case.
#[must_use]
pub fn clause_quotes_polars(rule: Rule) -> bool {
    CLAUSES_QUOTING_POLARS.contains(&rule)
}

/// Whether the rule governs the entry `entry` standing in `context`, as a
/// start or a link: it is the entry the rule is about, or the entry is the
/// last of a chain in the context the rule is about.
#[must_use]
pub fn rule_governs(rule: Rule, entry: &str, context: Context) -> bool {
    match rule {
        Rule::ElementOnlyInPivotAggregate => entry == "polars.element",
        Rule::PivotAggregateGivesOneValue => context == Context::step(Outer::PivotAggregate),
        Rule::HavingGivesOneValue => context == Context::step(Outer::Having),
        Rule::JoinKeyNamesAreNotRepeated => context.is_join_key(),
        Rule::KeyIsElementwise => context.is_join_key() || context.is_a_group_window_key(),
        Rule::FoldedFunctionIsNoJoinKey => {
            matches!(context.outer(), Outer::JoinLeft | Outer::JoinRight)
                && matches!(entry, "polars.datetime" | "polars.duration")
        }
        Rule::AliasIsNoJoinKey => {
            is_made_with_an_alias(entry)
                && matches!(context.outer(), Outer::JoinLeft | Outer::JoinRight)
        }
        // A matter of the values a call is given, whatever context it stands in.
        Rule::AngleIsNotOfAStruct
        | Rule::AppendWithoutUpcastMeetsOneDtype
        | Rule::ConcatArrMeetsOneDtype
        | Rule::FormatPlacesAreTheArguments
        | Rule::FlatNumberIsNoList
        | Rule::NameKeepNeedsAColumn
        | Rule::ColumnPlaceIsInTheTable
        | Rule::OneOrZeroFitsTheDtype
        | Rule::PivotAggregateReadsNoColumn
        | Rule::OverlappingIsNotLeftmost
        | Rule::ReplacementListMeetsThePatterns
        | Rule::ReplacementListsHoldNoNull
        | Rule::DurationIsValid
        | Rule::ElementDtypeIsImplemented
        | Rule::ElementDtypeIsMeasured
        | Rule::ArrayCutIsOfAConstant
        | Rule::ArrayPlaceIsInTheWidth
        | Rule::ArrayCutKeepsItsDtype
        | Rule::PlaceIsNotAStruct
        | Rule::ArraysMeetAtOneWidth
        | Rule::MomentsShareAZone
        | Rule::NanosecondMomentIsHeld
        | Rule::NanosecondMomentHasAYear
        | Rule::SampleTakesNOrAFraction
        | Rule::SeedIsUnsigned
        | Rule::JsonPathIsValid
        | Rule::FieldIsOfTheStruct
        | Rule::FieldNamesFitTheStruct
        | Rule::GroupKeysDependOnTheTable
        | Rule::GroupWindowReadsTheTable
        | Rule::GroupedNamesAreDistinct
        | Rule::IsInTakesAList
        | Rule::KeptOrderNeedsKeysOfTheRows
        | Rule::KeyFlagsAreOneForEachKey
        | Rule::UniqueKeysAreNotEmpty
        | Rule::ExplodeTakesAColumn
        | Rule::ExplodeTakesListsAndArrays
        | Rule::GatherIndicesAreWholeNumbers
        | Rule::UnnestTakesStructs
        | Rule::UnnestFieldsMeetNoColumn
        | Rule::UnpivotNamesMeetNoColumn
        | Rule::UnpivotValuesShareADtype
        | Rule::UniqueKeyIsNotABareValue
        | Rule::FillNullTakesAValueOrAStrategy
        | Rule::FillNullLimitNeedsADirection
        | Rule::ShiftFillMeetsTheShiftedDtype
        | Rule::LiteralBesideValuesInAGroup
        | Rule::LookupListIsTyped
        | Rule::StructKeyIsNotFilledWithANumber
        | Rule::StructIsNoBoundOfALiteral
        | Rule::MomentIsNotShiftedInAnOpenNumber
        | Rule::BoundNeedsADtype
        | Rule::OpenNumberIsNotFloorDividedByANull
        | Rule::ReinterpretTakesSignedOrADtype
        | Rule::OpenNumberIsNotReinterpreted
        | Rule::OneColumnIsNeeded
        | Rule::ParameterTakesOneValue
        | Rule::PatternIsValid
        | Rule::RangeIsValid
        | Rule::ReplacementValuesMatchInNumber
        | Rule::DecimalScaleIsInRange
        | Rule::EwmDecayIsValid
        | Rule::EwmKeyMatchesTheValues
        | Rule::HolidaysAreAListOfDates
        | Rule::IntegerBaseFitsThirtyTwoBits
        | Rule::RollingKeyMatchesTheValues
        | Rule::RollingMinSamplesFitsTheWindow
        | Rule::RollingValuesAreNotAStruct
        | Rule::StrptimeDtypeIsATime
        | Rule::StructArithmeticNeedsNumbers
        | Rule::StructIsFilledForwardOrBackward
        | Rule::TimeFormatIsReadable
        | Rule::TimeZoneIsValid
        | Rule::ToStructNamesAreDistinct
        | Rule::TypedListElementsFitTheirDtype
        | Rule::TypedListIsGivenAListDtype
        | Rule::TypedListMeetsOneDtype
        | Rule::ValuesMeetInCount
        | Rule::WeekMaskHasABusinessDay
        | Rule::WeekMaskIsSevenFlags
        | Rule::WindowInputIsNotCounted
        | Rule::WindowInputIsNotWidened
        | Rule::WrittenNamesAreDistinct
        | Rule::ZfillWidthFits => false,
        Rule::ConditionPredicateIsBoolean
        | Rule::FilterPredicateIsBoolean
        | Rule::HavingCastsToBoolean => rule_needs_boolean_end(rule, context),
    }
}

/// The rules that govern `entry` standing in `context`.
#[must_use]
pub fn governing(entry: &str, context: Context) -> Vec<Rule> {
    Rule::ALL
        .into_iter()
        .filter(|&rule| rule_governs(rule, entry, context))
        .collect()
}

/// The rule that forbids `entry` to start or continue a chain in
/// `context`, if one does.
#[must_use]
pub fn forbids(entry: &str, context: Context) -> Option<Rule> {
    if entry == "polars.element" && context.outer() != Outer::PivotAggregate {
        return Some(Rule::ElementOnlyInPivotAggregate);
    }
    (is_made_with_an_alias(entry) && matches!(context.outer(), Outer::JoinLeft | Outer::JoinRight))
        .then_some(Rule::AliasIsNoJoinKey)
}

/// Whether the entry is an `alias` or a start that Python makes with one: `row_index`, `ones` and
/// `zeros` write the name they give it by an alias, which Polars refuses in a join's key.
fn is_made_with_an_alias(entry: &str) -> bool {
    matches!(
        entry,
        "Expr.alias" | "polars.row_index" | "polars.ones" | "polars.zeros"
    )
}

/// The rule that forbids `entry` to follow a value of the dtype `receiver`, with what the
/// element lacks, if one does: Polars panics where the rows run on the smallest and the largest
/// of an array of anything but whole numbers and floats, on its values reversed, and on the
/// mean of a list of `Float16`.
///
/// The tables never run what a rule refuses, and a document is refused before Polars is asked.
#[must_use]
pub fn forbids_receiver(entry: &str, receiver: &Dtype) -> Option<(Rule, String)> {
    let said = match (entry, receiver) {
        ("Expr.arr.min" | "Expr.arr.max" | "Expr.reverse", Dtype::Array(element, _))
            if !is_integer_or_float(element) =>
        {
            let what = match entry {
                "Expr.arr.min" => "`arr.min`",
                "Expr.arr.max" => "`arr.max`",
                _ => "`reverse`",
            };
            format!("{what} of an `Array` of `{}`", dtype_name(element))
        }
        ("Expr.list.mean", Dtype::List(element)) if **element == Dtype::Float16 => {
            format!("`list.mean` of a `List` of `{}`", dtype_name(element))
        }
        (
            "Expr.rolling_mean"
            | "Expr.rolling_mean_by"
            | "Expr.rolling_median"
            | "Expr.rolling_median_by"
            | "Expr.rolling_quantile"
            | "Expr.rolling_quantile_by"
            | "Expr.rolling_std"
            | "Expr.rolling_std_by"
            | "Expr.rolling_var"
            | "Expr.rolling_var_by",
            Dtype::Struct(_),
        ) => {
            return Some((
                Rule::RollingValuesAreNotAStruct,
                format!("expression of dtype `{}`", dtype_name(receiver)),
            ));
        }
        _ => return None,
    };
    Some((Rule::ElementDtypeIsImplemented, said))
}

/// The rule that forbids `entry` the whole numbers it is given, if one does, with the words that say
/// why: a seed below nothing, which Python cannot convert to the unsigned whole number it passes
/// to Polars, whichever method takes it, and a rolling window that needs more samples than
/// it holds, which Polars refuses for the sum, the smallest, the largest, the mean, the median,
/// the standard deviation, the variance, a quantile and a rank of a count of values, and the
/// correlation and the covariance of two such windows. A quantile's window is 2 values where it is
/// not given. The skew and the kurtosis are given nothing for it. The seed is judged first, for
/// Python converts every argument before it asks Polars, so a rolling rank given a seed below
/// nothing and more samples than its window holds is refused for the seed.
#[must_use]
pub fn forbids_numbers(entry: &str, numbers: &[(&str, i64)]) -> Option<(Rule, String)> {
    if let Some((_, seed)) = numbers.iter().find(|(name, _)| *name == "seed")
        && *seed < 0
    {
        return Some((Rule::SeedIsUnsigned, format!("`seed={seed}`")));
    }
    let default = match entry {
        "Expr.rolling_quantile" => Some(2),
        "Expr.rolling_sum"
        | "Expr.rolling_min"
        | "Expr.rolling_max"
        | "Expr.rolling_mean"
        | "Expr.rolling_median"
        | "Expr.rolling_std"
        | "Expr.rolling_var"
        | "Expr.rolling_rank"
        | "polars.rolling_corr"
        | "polars.rolling_cov" => None,
        _ => return None,
    };
    let given = |name: &str| {
        numbers
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, number)| *number)
    };
    let samples = given("min_samples")?;
    let window = given("window_size").or(default)?;
    (samples > window).then(|| {
        (
            Rule::RollingMinSamplesFitsTheWindow,
            format!("`min_samples` ({samples}) should be <= `window_size` ({window})"),
        )
    })
}

/// The rule that forbids a call the week mask it is given, if one does, with Python's words or
/// Polars' for it: `mask` is the flags as typed, each true, false or unset, and none for a call
/// that is given no week mask, which takes Monday to Friday. A mask that is not seven flags, or has
/// one that is unset, is refused by Python before Polars is asked; a mask of seven that are all off
/// is refused by Polars when it collects the rows, whatever they are, and not before.
#[must_use]
pub fn forbids_week_mask(mask: Option<&[Option<bool>]>) -> Option<(Rule, String)> {
    let mask = mask?;
    if mask.len() != 7 {
        return Some((
            Rule::WeekMaskIsSevenFlags,
            format!("expected a sequence of length 7 (got {})", mask.len()),
        ));
    }
    if mask.contains(&None) {
        return Some((
            Rule::WeekMaskIsSevenFlags,
            "'None' is not an instance of 'bool'".to_owned(),
        ));
    }
    (!mask.contains(&Some(true))).then(|| {
        (
            Rule::WeekMaskHasABusinessDay,
            "`week_mask` must have at least one business day".to_owned(),
        )
    })
}

/// The rule that forbids the step `unique` the keys it is given, if one does: a list of none, which
/// Polars refuses when it collects the rows. `keys` is how many keys the list holds.
#[must_use]
pub fn forbids_unique_keys(keys: usize) -> Option<(Rule, String)> {
    (keys == 0).then(|| {
        (
            Rule::UniqueKeysAreNotEmpty,
            "at least one key is required in a group_by operation".to_owned(),
        )
    })
}

/// The rule that forbids the step `unique` a key that is a number or a flag written alone, which
/// Python reads as no column, selector or expression. `kind` names its Python type, as Python's
/// words do: `int`, `float` or `bool`.
#[must_use]
pub fn forbids_unique_bare_key(kind: &str) -> (Rule, String) {
    (
        Rule::UniqueKeyIsNotABareValue,
        format!("cannot turn '{kind}' into selector"),
    )
}

/// Whether a column name is a pattern, as Polars and Python read it: a name that starts with `^` and
/// ends with `$` picks the columns it matches, and is no column's name.
#[must_use]
pub fn is_a_pattern(name: &str) -> bool {
    name.starts_with('^') && name.ends_with('$')
}

/// The rule that forbids the step `explode` no column at all: `columns` and `more_columns` name `names`
/// columns in all, which Polars refuses where it plans the step.
#[must_use]
pub fn forbids_explode_of_none(names: usize) -> Option<(Rule, String)> {
    (names == 0).then(|| {
        (
            Rule::ExplodeTakesAColumn,
            "no columns provided in explode".to_owned(),
        )
    })
}

/// The rule that forbids the step `gather` indices of a class that is no whole number.
#[must_use]
pub fn forbids_gather_indices_of(class: Representative) -> Option<(Rule, String)> {
    let whole = matches!(
        class,
        Representative::Int8
            | Representative::Int16
            | Representative::Int32
            | Representative::Int64
            | Representative::Int128
            | Representative::UInt8
            | Representative::UInt16
            | Representative::UInt32
            | Representative::UInt64
            | Representative::UInt128
    );
    (!whole).then(|| {
        (
            Rule::GatherIndicesAreWholeNumbers,
            format!(
                "`gather` indices must have integer dtype, got `{}`",
                dtype_name(&class.example_dtype())
            ),
        )
    })
}

/// The rule that forbids the step `explode` a column that is neither a list nor an array.
#[must_use]
pub fn forbids_explode_of(dtype: &Dtype) -> Option<(Rule, String)> {
    (!matches!(dtype, Dtype::List(_) | Dtype::Array(..))).then(|| {
        (
            Rule::ExplodeTakesListsAndArrays,
            format!(
                "`explode` operation not supported for dtype `{}`",
                dtype_name(dtype)
            ),
        )
    })
}

/// The rule that forbids the step `unnest` a column that is not a struct.
#[must_use]
pub fn forbids_unnest_of(dtype: &Dtype) -> Option<(Rule, String)> {
    (!matches!(dtype, Dtype::Struct(_))).then(|| {
        (
            Rule::UnnestTakesStructs,
            format!(
                "invalid dtype: expected 'Struct', got '{}'",
                dtype_name(dtype)
            ),
        )
    })
}

/// The rule that forbids the step `unnest` a name given twice: the name and the column or field it
/// meets.
#[must_use]
pub fn forbids_unnest_name(name: &str) -> (Rule, String) {
    (
        Rule::UnnestFieldsMeetNoColumn,
        format!("column with name '{name}' has more than one occurrence"),
    )
}

/// The rule that forbids the step `unpivot` a name for the column it adds that is a column of the table
/// or the name of the other.
#[must_use]
pub fn forbids_unpivot_name(name: &str) -> (Rule, String) {
    (
        Rule::UnpivotNamesMeetNoColumn,
        format!("duplicate column name '{name}'"),
    )
}

/// The dtype that the dtype `held` of the columns an unpivot has turned into rows so far and the dtype
/// `next` of the column after them meet in, where one of them is the dtype Null, a binary, a categorical
/// or an enum, which the tables have no class of; `None` where neither is, which the tables judge as
/// `polars.coalesce` of the two. Polars finds the dtype of the one column of values by taking the dtype
/// of each column, in the order the step names them, with the dtype it found for the columns before it,
/// starting from the dtype Null, so that a step of any number of columns is judged one column at a time.
/// The dtype Null meets any dtype in that dtype. A binary, a categorical and an enum meet only a text,
/// the dtype Null and their own dtype: a text beside a binary gives the binary and a text beside a
/// categorical or an enum gives the text, whichever comes first, and a number, a flag, a date, a moment,
/// a decimal, a list, an array or a struct, or another of the three, has none with them. Two enums, and
/// two categoricals, are left to Polars, which tells them apart by categories the walk does not read
/// (#237). A dtype the walk does not know is judged by none: `None`.
///
/// # Errors
///
/// The rule that forbids the step and Polars' words, where the two dtypes have none in common.
#[must_use]
pub fn unpivot_opaque_meeting(held: &Dtype, next: &Dtype) -> Option<Result<Dtype, (Rule, String)>> {
    if *next == Dtype::Null {
        return Some(Ok(held.clone()));
    }
    if *held == Dtype::Null {
        return Some(Ok(next.clone()));
    }
    let refused = || {
        Err((
            Rule::UnpivotValuesShareADtype,
            format!("failed to determine supertype of {held} and {next}"),
        ))
    };
    // What a binary, a categorical or an enum meets in with a dtype that is none of the three.
    let with_other = |kind: Opaque, opaque: &Dtype, other: &Dtype| match other {
        Dtype::String => Some(Ok(match kind {
            Opaque::Binary => opaque.clone(),
            Opaque::Categorical | Opaque::Enum => Dtype::String,
        })),
        Dtype::Unclassified { .. } => None,
        _ => Some(refused()),
    };
    match (Opaque::of(held), Opaque::of(next)) {
        (None, None) => None,
        (Some(first), Some(second)) => Some(if first == second {
            Ok(held.clone())
        } else {
            refused()
        }),
        (Some(kind), None) => with_other(kind, held, next),
        (None, Some(kind)) => with_other(kind, next, held),
    }
}

/// What `fill_null` is given: whether a value, a strategy and a limit are, and which strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillGiven<'word> {
    /// Whether a value is given.
    pub value: bool,
    /// The strategy, where one is given.
    pub strategy: Option<&'word str>,
    /// Whether a limit is given.
    pub limit: bool,
}

/// The rule that forbids `fill_null` what it is given, if one does, with Python's words and in the
/// order Python checks them: a value and a strategy together, neither of them, and a limit beside
/// anything but the strategy `forward` or `backward`.
#[must_use]
pub fn forbids_fill_given(given: FillGiven<'_>) -> Option<(Rule, String)> {
    if given.value && given.strategy.is_some() {
        return Some((
            Rule::FillNullTakesAValueOrAStrategy,
            "cannot specify both `value` and `strategy`".to_owned(),
        ));
    }
    if !given.value && given.strategy.is_none() {
        return Some((
            Rule::FillNullTakesAValueOrAStrategy,
            "must specify either a fill `value` or `strategy`".to_owned(),
        ));
    }
    (given.limit && !matches!(given.strategy, Some("forward" | "backward"))).then(|| {
        (
            Rule::FillNullLimitNeedsADirection,
            "can only specify `limit` when strategy is set to 'backward' or 'forward'".to_owned(),
        )
    })
}

/// What `reinterpret` is given: whether `signed` is, as a flag and not as none, and whether a dtype
/// is, whether the tables have a class of it or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReinterpretGiven {
    /// Whether `signed` is given a flag.
    pub signed: bool,
    /// Whether a `dtype` is given.
    pub dtype: bool,
}

/// The rule that forbids `reinterpret` what it is given, if one does, with Python's words: neither
/// of `signed` and `dtype`, and both.
#[must_use]
pub fn forbids_reinterpret_given(given: ReinterpretGiven) -> Option<(Rule, String)> {
    (given.signed == given.dtype).then(|| {
        (
            Rule::ReinterpretTakesSignedOrADtype,
            "reinterpret requires exactly one of `signed` or `dtype` to be specified".to_owned(),
        )
    })
}

/// What `sample` is given: whether `n` is, and whether a `fraction` is, a null typed in counting as
/// given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleGiven {
    /// Whether `n` is given.
    pub n: bool,
    /// Whether a `fraction` is given.
    pub fraction: bool,
}

/// The rule that forbids `sample` what it is given, if one does, with Python's words: both `n` and a
/// `fraction`.
#[must_use]
pub fn forbids_sample_given(given: SampleGiven) -> Option<(Rule, String)> {
    (given.n && given.fraction).then(|| {
        (
            Rule::SampleTakesNOrAFraction,
            "cannot specify both `n` and `fraction`".to_owned(),
        )
    })
}

/// A dtype the tables have no class of that a shift meets: a binary, a categorical and an enum, which
/// Polars fills with text and nulls and with a value of the same dtype, and with none other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opaque {
    /// `Binary`.
    Binary,
    /// `Categorical`.
    Categorical,
    /// `Enum`.
    Enum,
}

impl Opaque {
    /// The dtype of the tables' no class that `dtype` is, if it is one of the three.
    #[must_use]
    pub fn of(dtype: &Dtype) -> Option<Self> {
        match dtype {
            Dtype::Unclassified { name, .. } => match name.as_str() {
                "Binary" => Some(Self::Binary),
                "Categorical" => Some(Self::Categorical),
                "Enum" => Some(Self::Enum),
                _ => None,
            },
            _ => None,
        }
    }
}

/// What a shift shifts, as far as the rule reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shifted {
    /// A value of a class of the tables.
    Class(Representative),
    /// A value of a dtype of the tables' no class.
    Opaque(Opaque),
}

/// What a shift is filled with, as far as the rule reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftFill {
    /// A number typed without a dtype, which Polars keeps open.
    OpenNumber,
    /// A value of a class of the tables, a null given a dtype among them.
    Class(Representative),
    /// A value of a dtype of the tables' no class.
    Opaque(Opaque),
}

/// The rule that forbids `shift` the fill it is given beside what it shifts, if one does: the two have
/// no dtype in common. Polars' development branch refuses such a pair when it plans the shift, all
/// but a struct shifted with a number written without a dtype, an upcast it marks to raise an error
/// in 3.0; Polars 2.2.0 does not refuse them when it plans them, and refuses some, panics on some and
/// gives a column for others when it runs them. A list, an array or a struct has one with a
/// value of a class of the tables, which the tables judge, and with none written without a dtype; a
/// binary, a categorical or an enum has one with a text, the dtype Null and a value of its own dtype,
/// and with no number, flag, decimal, date, time of day, moment, length of time, list, array or
/// struct; and a value of such
/// a dtype fills a text, the dtype Null and its own dtype, and no other, a nested one included. The
/// tables judge the fills of a class beside a class, which are left to them where neither is a dtype
/// of no class.
#[must_use]
pub fn forbids_shift_fill(shifted: Shifted, fill: ShiftFill) -> Option<(Rule, String)> {
    let nested_or_opaque = |shifted: Shifted| match shifted {
        Shifted::Opaque(_) => true,
        Shifted::Class(class) => matches!(
            class,
            Representative::List(_) | Representative::Array(_) | Representative::Struct
        ),
    };
    let takes_any_dtype = |shifted: Shifted| {
        matches!(
            shifted,
            Shifted::Class(Representative::String | Representative::Null)
        )
    };
    let refused = match fill {
        ShiftFill::OpenNumber => nested_or_opaque(shifted),
        ShiftFill::Class(class) => {
            matches!(shifted, Shifted::Opaque(_))
                && !matches!(class, Representative::String | Representative::Null)
        }
        ShiftFill::Opaque(fill) => match shifted {
            Shifted::Opaque(shifted) => shifted != fill,
            shifted => !takes_any_dtype(shifted),
        },
    };
    refused.then(|| {
        (
            Rule::ShiftFillMeetsTheShiftedDtype,
            "no supertype of the shifted dtype and `fill_value`".to_owned(),
        )
    })
}

/// The rule that forbids a call the flags it is given for each key, if one does, with Python's
/// words: `flags` are those typed in as a list, each true, false or unset, for `keys` keys, and
/// `parameter` and `of` the names of the parameter of flags and of the parameter that holds the keys.
/// A list of another length is refused by `extend_bool`, and one that holds a flag that is unset by
/// the binding, before Polars is asked.
#[must_use]
pub fn forbids_key_flags(
    parameter: &str,
    of: &str,
    flags: &[Option<bool>],
    keys: usize,
) -> Option<(Rule, String)> {
    if flags.len() != keys {
        return Some((
            Rule::KeyFlagsAreOneForEachKey,
            format!(
                "the length of `{parameter}` ({}) does not match the length of `{of}` ({keys})",
                flags.len()
            ),
        ));
    }
    flags.contains(&None).then(|| {
        (
            Rule::KeyFlagsAreOneForEachKey,
            "'None' is not an instance of 'bool'".to_owned(),
        )
    })
}

/// The rule that forbids `entry` the flags of a method that finds many texts at once, if one does:
/// matches that overlap are not asked for together with the match that starts first, which Python
/// refuses before it asks Polars.
#[must_use]
pub fn forbids_match_flags(entry: &str, options: &[(&str, &str)]) -> Option<(Rule, String)> {
    if !matches!(entry, "Expr.str.extract_many" | "Expr.str.find_many") {
        return None;
    }
    let set = |name: &str| options.iter().any(|(n, w)| *n == name && *w == "true");
    (set("overlapping") && set("leftmost")).then(|| {
        (
            Rule::OverlappingIsNotLeftmost,
            "can not match overlapping patterns when leftmost == True".to_owned(),
        )
    })
}

/// A list of texts that `replace_many` is given, as the rules read it where it is typed in with
/// `polars.lit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedTexts {
    /// `lit(None, dtype=List(String))`, one null where a list is meant, which Polars answers with
    /// nulls before it reads anything else of the two lists.
    NullList,
    /// A list of `len` elements, of which one or more are null where `null` is true.
    List {
        /// How many elements the list holds.
        len: usize,
        /// Whether one of them is null.
        null: bool,
    },
}

/// The rule that forbids `replace_many` the two lists of texts it is given, where both are typed in
/// with `polars.lit`, in the order Polars checks them: a null list on either side gives nulls
/// whatever the other holds and is checked no further; otherwise what replaces is one text or as many
/// as the texts it replaces, and then no null is among them, where the single null of a list of one
/// that replaces no pattern is broadcast to nothing. A list that an expression gives is no list
/// typed in, and the rule reads none. For an expression of the table's columns the rows decide
/// whether it is empty, a null list, how long it is and whether a null stands in it, and Polars
/// accepts the pair for some rows whatever the other list is. An expression may also give the same
/// list on every table, as a list typed in taken as its first value does, which the rule could read
/// and does not, a gap of the walk (#258). The rule judges no pair of which one is an expression and
/// leaves it to Polars.
#[must_use]
pub fn forbids_replacement_lists(
    patterns: TypedTexts,
    replacements: TypedTexts,
) -> Option<(Rule, String)> {
    let (
        TypedTexts::List {
            len: patterns_len,
            null: patterns_null,
        },
        TypedTexts::List {
            len: replacements_len,
            null: replacements_null,
        },
    ) = (patterns, replacements)
    else {
        return None;
    };
    if replacements_len != 1 && replacements_len != patterns_len {
        return Some((
            Rule::ReplacementListMeetsThePatterns,
            format!(
                "can't broadcast a list of {replacements_len} to the {patterns_len} it replaces"
            ),
        ));
    }
    let replaces_nothing = patterns_len == 0 && replacements_len == 1;
    (patterns_null || (replacements_null && !replaces_nothing)).then(|| {
        (
            Rule::ReplacementListsHoldNoNull,
            "'patterns'/'replace_with' should not have nulls".to_owned(),
        )
    })
}

/// The rule that forbids `entry` the decay it is given, if one does, with Python's words for it: an
/// exponentially weighted method over the rows is given exactly one of `com`, `span`, `half_life`
/// and `alpha`, and the one given is in the range of its way. `floats` are the numbers the call is
/// given, each by the parameter that holds it, and `None` is the call before it is given any, as
/// an offer of the method is.
#[must_use]
pub fn forbids_decay(entry: &str, floats: Option<&[(&str, f64)]>) -> Option<(Rule, String)> {
    let floats = floats?;
    let entry = crate::entry(entry)?;
    let ways: Vec<Decay> = entry
        .parameters()
        .iter()
        .filter_map(crate::Parameter::decay)
        .collect();
    if ways.is_empty() {
        return None;
    }
    let given: Vec<(Decay, f64)> = ways
        .into_iter()
        .filter_map(|way| {
            floats
                .iter()
                .find(|(name, _)| *name == way.parameter())
                .map(|(_, number)| (way, *number))
        })
        .collect();
    alpha_of(&given)
        .err()
        .map(|said| (Rule::EwmDecayIsValid, said))
}

/// The rule that forbids `entry` what it is given to read text as a time, a decimal or a whole
/// number, if one does, with the words that say why. Each holds whatever the text is, on a table
/// with rows or none, or is Python's own, made before Polars is asked:
///
/// - the format of a date or a moment that is exact, which Polars compiles before it reads a row;
/// - the dtype `strptime` is given, which Python reads to choose the method it calls, and the format
///   it passes to that method;
/// - the scale of a decimal, which Python passes on as an unsigned whole number and Polars holds to
///   the 38 digits of the decimal it makes;
/// - the base of a whole number, where it is typed in, which Polars casts to an unsigned whole number
///   of 32 bits;
/// - the selector `*` as the time zone of a moment read by a format that holds no offset, which Polars
///   refuses, whatever the text, on a table with rows or none where the format is given, and
///   where it reads a row if it infers the format.
///
/// `options` are the words of the flags and of the dtype, by their parameters, as the walk reads them
/// of the call, where a flag not given is its default.
#[must_use]
pub fn forbids_conversion(
    entry: &str,
    names: &[(&str, &str)],
    numbers: &[(&str, i64)],
    constants: &[(&str, Constant)],
    options: &[(&str, &str)],
    time_zones: &[(&str, Option<&str>)],
    read_as: Option<&Dtype>,
) -> Option<(Rule, String)> {
    let word = |name: &str| {
        options
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, word)| *word)
    };
    let of_a_format = |reading: Reading| {
        let format = names.iter().find(|(name, _)| *name == "format")?.1;
        reading
            .forbids_format(format, word("exact") != Some("false"))
            .map(|said| (Rule::TimeFormatIsReadable, said.to_owned()))
    };
    // A moment in nanoseconds that a format with no year makes, which Polars reads as the year 1.
    let in_nanoseconds = || {
        let format = names.iter().find(|(name, _)| *name == "format")?.1;
        forbids_nanoseconds_without_a_year(read_as?, format, word("exact") != Some("false"))
            .map(|said| (Rule::NanosecondMomentHasAYear, said.to_owned()))
    };
    match entry {
        "Expr.str.to_date" => of_a_format(Reading::Date),
        "Expr.str.to_datetime" => {
            let format = names
                .iter()
                .find(|(name, _)| *name == "format")
                .map(|(_, f)| *f);
            time_zones
                .iter()
                .any(|(_, zone)| *zone == Some("*"))
                .then(|| format.is_none_or(|format| !has_an_offset(format)))
                .filter(|refused| *refused)
                .map(|_| {
                    (
                        Rule::TimeZoneIsValid,
                        "the selector `*` is the spelling of a dtype that stands for every time \
                         zone, and no zone a moment is made in, which Polars refuses where the \
                         text is read by a format that holds no offset"
                            .to_owned(),
                    )
                })
                .or_else(|| of_a_format(Reading::moment(None, None)))
                .or_else(in_nanoseconds)
        }
        "Expr.str.strptime" => {
            let dtype = Representative::from_name(word("dtype")?)
                .map_or(Dtype::Null, Representative::example_dtype);
            match Reading::of_dtype(&dtype) {
                Ok(reading) => of_a_format(reading).or_else(in_nanoseconds),
                Err(said) => Some((Rule::StrptimeDtypeIsATime, said)),
            }
        }
        "Expr.str.to_decimal" => {
            let scale = numbers.iter().find(|(name, _)| *name == "scale")?.1;
            forbids_scale(scale).map(|said| (Rule::DecimalScaleIsInRange, said))
        }
        "Expr.str.to_integer" => {
            let base = constants
                .iter()
                .find(|(name, _)| *name == "base")?
                .1
                .whole()?;
            forbids_base(base).map(|said| (Rule::IntegerBaseFitsThirtyTwoBits, said))
        }
        _ => None,
    }
}

/// The rule that says a key a method follows must be given as many values as the values the
/// method follows: the one of the exponentially weighted methods, which Polars holds to the
/// count of the values without exception, or the one of the rolling methods, which it holds to
/// only where the values it follows hold any.
#[must_use]
pub fn key_count_rule(entry: &str) -> Rule {
    if entry.starts_with("Expr.ewm_") {
        Rule::EwmKeyMatchesTheValues
    } else {
        Rule::RollingKeyMatchesTheValues
    }
}

/// Whether `entry` is one of the four sets of two lists, which are given the other list as `other`.
#[must_use]
pub fn is_a_set_of_lists(entry: &str) -> bool {
    matches!(
        entry,
        "Expr.list.set_union"
            | "Expr.list.set_difference"
            | "Expr.list.set_intersection"
            | "Expr.list.set_symmetric_difference"
    )
}

/// Whether a set of two lists, which gives the list of the elements both are made of, meets its
/// elements in a dtype that its kernel has no implementation for, so that it panics where the rows
/// run: `first` and `second` are the dtypes of the elements of the two lists, and a null column is a
/// list of nulls as it stands. Polars makes the elements of two lists of the dtype it finds a
/// supertype of them in. The kernel has none for a struct, and one is met where a number meets a
/// struct of one field, where a null meets any struct, and where two structs have the same names of
/// fields, in the order of either and of any dtypes, for it merges structs by their names. Text
/// meets a struct as text, and a moment, a `Boolean`, a binary or a list does not meet one, which
/// Polars refuses with an error, as it refuses a number beside a struct of two fields or more, and
/// two structs of other names, where the rows run. The kernel has none either for the elements
/// `Null` where they meet a null, a list or an array, which it makes of them the dtype of the other.
#[must_use]
pub fn meets_without_a_kernel(first: &Dtype, second: &Dtype) -> bool {
    fn is_a_number(dtype: &Dtype) -> bool {
        matches!(
            dtype,
            Dtype::Int8
                | Dtype::Int16
                | Dtype::Int32
                | Dtype::Int64
                | Dtype::Int128
                | Dtype::UInt8
                | Dtype::UInt16
                | Dtype::UInt32
                | Dtype::UInt64
                | Dtype::UInt128
                | Dtype::Float16
                | Dtype::Float32
                | Dtype::Float64
        )
    }
    match (first, second) {
        (Dtype::Struct(one), Dtype::Struct(other)) => {
            one.len() == other.len()
                && one
                    .iter()
                    .all(|field| other.iter().any(|held| held.name() == field.name()))
        }
        (Dtype::Null, Dtype::Struct(_) | Dtype::Null | Dtype::List(_) | Dtype::Array(..))
        | (Dtype::Struct(_) | Dtype::List(_) | Dtype::Array(..), Dtype::Null) => true,
        (number, Dtype::Struct(fields)) | (Dtype::Struct(fields), number) => {
            is_a_number(number) && fields.len() == 1
        }
        _ => false,
    }
}

/// The dtype of the elements of a list or an array, none for another dtype, and a null column
/// is met as the nulls it holds.
const fn elements_of(dtype: &Dtype) -> Option<&Dtype> {
    match dtype {
        Dtype::List(element) | Dtype::Array(element, _) => Some(element),
        Dtype::Null => Some(&Dtype::Null),
        _ => None,
    }
}

/// The rule that forbids `entry` to be given an argument of the dtype `argument` for `parameter`
/// after a value of the dtype `receiver`, with what is the matter, if one does: `is_in` looks the
/// value up in a list or an array, and Polars deprecates a collection nested as deeply as the
/// value, which a column of its own dtype is, and panics on one value looked up in another.
///
/// The tables never run what a rule refuses, and a document is refused before Polars is asked.
#[must_use]
pub fn forbids_argument(
    entry: &str,
    parameter: &str,
    receiver: &Dtype,
    argument: &Dtype,
) -> Option<(Rule, String)> {
    if matches!(entry, "Expr.list.get" | "Expr.arr.get")
        && parameter == "index"
        && matches!(argument, Dtype::Struct(_))
    {
        return Some((
            Rule::PlaceIsNotAStruct,
            format!("`index` `{}`", dtype_name(argument)),
        ));
    }
    // The kernel of the sets of two lists has no implementation for the elements `Null` and `Struct`:
    // it panics where the rows run when the elements of the two lists meet in one.
    if is_a_set_of_lists(entry)
        && parameter == "other"
        && matches!(receiver, Dtype::List(_))
        && elements_of(receiver)
            .zip(elements_of(argument))
            .is_some_and(|(first, second)| meets_without_a_kernel(first, second))
    {
        return Some((
            Rule::ElementDtypeIsImplemented,
            format!("`other` `{}`", dtype_name(argument)),
        ));
    }
    // The angle of a point is asked of the two values it is given: the first stands as the receiver
    // and the second as the argument, and the first alone is judged beside one of its own dtype.
    if entry == "polars.arctan2"
        && matches!(parameter, "y" | "x")
        && let Some(struct_) = [receiver, argument]
            .into_iter()
            .find(|dtype| matches!(dtype, Dtype::Struct(_)))
    {
        return Some((
            Rule::AngleIsNotOfAStruct,
            format!("`arctan2` of `{}`", dtype_name(struct_)),
        ));
    }
    (entry == "Expr.is_in"
        && parameter == "other"
        && nesting_level(receiver) == nesting_level(argument))
    .then(|| {
        (
            Rule::IsInTakesAList,
            format!("`other` `{}`", dtype_name(argument)),
        )
    })
}

/// The rule that forbids `entry` the constants and the options it is given, if one does, with the
/// words that say why: the three cuts of an array set to cut as an array are given an offset and a
/// length Polars reads as constants, and `get` of an array is given no place beyond the width of the
/// array that it reads, where it is not told to give a null there. `width` is that of the array the
/// call follows, where the chain knows it. The tables hold no line for either.
#[must_use]
pub fn forbids_constants(
    entry: &str,
    constants: &[(&str, Constant)],
    options: &[(&str, &str)],
    width: Option<usize>,
) -> Option<(Rule, String)> {
    let set = |name: &str, word: &str| options.iter().any(|(n, w)| *n == name && *w == word);
    if matches!(entry, "Expr.arr.head" | "Expr.arr.tail" | "Expr.arr.slice")
        && set("as_array", "true")
    {
        return constants
            .iter()
            .find_map(|(name, constant)| match constant {
                Constant::NotConstant => Some((
                    Rule::ArrayCutIsOfAConstant,
                    format!("`{name}` is not an integer literal"),
                )),
                Constant::Calculation => Some((
                    Rule::ArrayCutIsOfAConstant,
                    format!("`{name}` applies an operator other than `sub`"),
                )),
                Constant::Bare(_) | Constant::Whole(_) => None,
            });
    }
    if entry == "Expr.arr.get" && !set("null_on_oob", "true") {
        let width = i64::try_from(width?).ok()?;
        return constants
            .iter()
            .find_map(|(name, constant)| match constant {
                Constant::Bare(place)
                    if *name == "index" && (*place >= width || *place < width.saturating_neg()) =>
                {
                    Some((Rule::ArrayPlaceIsInTheWidth, format!("`index={place}`")))
                }
                _ => None,
            });
    }
    None
}

/// The width of the array that a cut of an array makes where `as_array` is set, from the constants
/// the cut is given, as Polars gives it: the first `n` values, the last `n` or the part from an
/// offset of a length, each cut to what the array holds, a length below nothing counting from the
/// end of the array. `width` is that of the array it follows. None where a number is no constant.
#[must_use]
pub fn width_of_an_array_cut(
    entry: &str,
    constants: &[(&str, Constant)],
    width: usize,
) -> Option<usize> {
    let given = |name: &str, default: i64| match constants.iter().find(|(given, _)| *given == name)
    {
        Some((_, constant)) => constant.whole(),
        None => Some(default),
    };
    let (offset, length) = match entry {
        "Expr.arr.head" => (0, given("n", 5)?),
        "Expr.arr.tail" => {
            let n = given("n", 5)?;
            (0_i64.wrapping_sub(n), n)
        }
        "Expr.arr.slice" => (given("offset", 0)?, given("length", i64::MAX)?),
        _ => return None,
    };
    let width = u64::try_from(width).ok()?;
    let length = u64::try_from(if length < 0 {
        (i64::try_from(width).ok()?.saturating_add(length)).max(0)
    } else {
        length
    })
    .ok()?;
    let (start, end) = if offset >= 0 {
        let offset = offset.unsigned_abs();
        (offset.min(width), offset.saturating_add(length).min(width))
    } else {
        let from_end = offset.unsigned_abs();
        let length = length.min(from_end);
        (
            width.saturating_sub(from_end),
            width.saturating_sub(from_end - length),
        )
    };
    usize::try_from(end - start).ok()
}

/// The rule that forbids `entry`, with `options` chosen, to cut an array of `receiver` as an array,
/// with the words that say why, if one does: where its elements are of a dtype that is stored as
/// another, Polars gives the dtype in the schema of the cut and the dtype it is stored as in its
/// rows. The tables hold no line for `as_array`.
#[must_use]
pub fn forbids_an_array_cut_of(
    entry: &str,
    options: &[(&str, &str)],
    receiver: &Dtype,
) -> Option<(Rule, String)> {
    if !matches!(entry, "Expr.arr.head" | "Expr.arr.tail" | "Expr.arr.slice")
        || !options
            .iter()
            .any(|(n, w)| *n == "as_array" && *w == "true")
    {
        return None;
    }
    let Dtype::Array(element, _) = receiver else {
        return None;
    };
    matches!(
        **element,
        Dtype::Date | Dtype::Time | Dtype::Datetime(..) | Dtype::Duration(_) | Dtype::Decimal(..)
    )
    .then(|| {
        (
            Rule::ArrayCutKeepsItsDtype,
            format!(
                "an `Array` of `{}` with `as_array=True`",
                dtype_name(element)
            ),
        )
    })
}

/// The rule that forbids a key that holds an aggregate beside a column, or a
/// column compared with a null, where `context` is a join's own key or the key of a window in
/// what a group by evaluates, if it does. Whether the key holds one is a
/// matter of the whole expression, which the caller found.
#[must_use]
pub fn forbids_non_elementwise_key(context: Context) -> Option<Rule> {
    (context.is_join_key() || context.is_a_group_window_key()).then_some(Rule::KeyIsElementwise)
}

/// The rule that forbids a moment or a length of time made of numbers typed in, where
/// `context` is a join's key or inside one, if it does. Whether the call is made of nothing else is a
/// matter of its arguments, which the caller found.
#[must_use]
pub fn forbids_a_folded_function_in_a_key(context: Context) -> Option<Rule> {
    matches!(context.outer(), Outer::JoinLeft | Outer::JoinRight)
        .then_some(Rule::FoldedFunctionIsNoJoinKey)
}

/// The rule that forbids a join's keys to repeat a pair of output names,
/// where `context` is a join's own key, if it does. Whether the keys of a
/// side repeat a name, and the keys they are paired with, is a matter of the
/// whole join, which the caller found.
#[must_use]
pub fn forbids_repeated_key_names(context: Context) -> Option<Rule> {
    context
        .is_join_key()
        .then_some(Rule::JoinKeyNamesAreNotRepeated)
}

/// The rule that forbids a chain to end in `context` with a value of the
/// dtype `result` and the shape `shape`, if one does.
///
/// `among_others` is how many other predicates stand beside the one the chain is, where it is an
/// item of a list of them.
///
/// `result` is `None` where the dtype is not known: a start takes the
/// dtype of a column, and a method that takes an argument gives a dtype
/// the argument decides. An end rule that is about a dtype does not refuse
/// what it does not know; the dtype is known to break it, or the rule is
/// silent.
#[must_use]
pub fn forbids_end(
    context: Context,
    result: Option<&ResultDtype>,
    shape: Shape,
    among_others: usize,
) -> Option<Rule> {
    let known_not_boolean =
        result.is_some_and(|result| result.class() != Some(Representative::Boolean));
    if context == Context::step(Outer::PivotAggregate) && shape != Shape::One {
        return Some(Rule::PivotAggregateGivesOneValue);
    }
    // A predicate of a `having` is one value for each group, which Polars casts to a `Boolean`
    // as it can where it stands alone, so a number is kept and a dtype it cannot cast is not.
    // Beside another predicate it is combined with it as a filter's are, which must be a
    // `Boolean`.
    // The value a condition gives is the predicate where the condition stands as it, so the
    // value of each branch is judged as the predicate is.
    if is_a_having_predicate(context) {
        if context.nested().is_none() && shape != Shape::One {
            return Some(Rule::HavingGivesOneValue);
        }
        let kept = |result: &ResultDtype| {
            if among_others == 0 {
                casts_to_boolean(result)
            } else {
                result.class() == Some(Representative::Boolean)
            }
        };
        return result
            .is_some_and(|result| !kept(result))
            .then_some(Rule::HavingCastsToBoolean);
    }
    if known_not_boolean {
        Rule::ALL
            .into_iter()
            .find(|&rule| rule_needs_boolean_end(rule, context))
    } else {
        None
    }
}

/// Whether `context` is the predicate of a `having` or the value a condition gives as it.
pub fn is_a_having_predicate(context: Context) -> bool {
    context.outer() == Outer::Having
        && matches!(context.nested(), None | Some(Nested::ConditionValue))
}

/// Whether some rule says a chain must end `Boolean` in `context`.
pub fn boolean_needed(context: Context) -> bool {
    Rule::ALL
        .into_iter()
        .any(|rule| rule_needs_boolean_end(rule, context))
}

/// Whether the rule says a chain must end `Boolean` in `context`. At most
/// one rule does, for no two of them govern the same context.
pub fn rule_needs_boolean_end(rule: Rule, context: Context) -> bool {
    match rule {
        Rule::ConditionPredicateIsBoolean => context.nested() == Some(Nested::ConditionPredicate),
        Rule::FilterPredicateIsBoolean => {
            context.outer() == Outer::Filter
                && matches!(context.nested(), None | Some(Nested::ConditionValue))
        }
        Rule::HavingCastsToBoolean => is_a_having_predicate(context),
        Rule::PivotAggregateGivesOneValue
        | Rule::HavingGivesOneValue
        | Rule::ElementOnlyInPivotAggregate
        | Rule::AliasIsNoJoinKey
        | Rule::NameKeepNeedsAColumn
        | Rule::ColumnPlaceIsInTheTable
        | Rule::OneOrZeroFitsTheDtype
        | Rule::PivotAggregateReadsNoColumn
        | Rule::FoldedFunctionIsNoJoinKey
        | Rule::GroupKeysDependOnTheTable
        | Rule::GroupWindowReadsTheTable
        | Rule::JoinKeyNamesAreNotRepeated
        | Rule::KeyIsElementwise
        | Rule::KeyFlagsAreOneForEachKey
        | Rule::UniqueKeysAreNotEmpty
        | Rule::ExplodeTakesAColumn
        | Rule::ExplodeTakesListsAndArrays
        | Rule::GatherIndicesAreWholeNumbers
        | Rule::UnnestTakesStructs
        | Rule::UnnestFieldsMeetNoColumn
        | Rule::UnpivotNamesMeetNoColumn
        | Rule::UnpivotValuesShareADtype
        | Rule::UniqueKeyIsNotABareValue
        | Rule::FillNullTakesAValueOrAStrategy
        | Rule::FillNullLimitNeedsADirection
        | Rule::ShiftFillMeetsTheShiftedDtype
        | Rule::KeptOrderNeedsKeysOfTheRows
        | Rule::LiteralBesideValuesInAGroup
        | Rule::LookupListIsTyped
        | Rule::StructKeyIsNotFilledWithANumber
        | Rule::StructIsNoBoundOfALiteral
        | Rule::MomentIsNotShiftedInAnOpenNumber
        | Rule::BoundNeedsADtype
        | Rule::OpenNumberIsNotFloorDividedByANull
        | Rule::ReinterpretTakesSignedOrADtype
        | Rule::OpenNumberIsNotReinterpreted
        | Rule::AngleIsNotOfAStruct
        | Rule::AppendWithoutUpcastMeetsOneDtype
        | Rule::ConcatArrMeetsOneDtype
        | Rule::FormatPlacesAreTheArguments
        | Rule::FlatNumberIsNoList
        | Rule::OverlappingIsNotLeftmost
        | Rule::ReplacementListMeetsThePatterns
        | Rule::ReplacementListsHoldNoNull
        | Rule::DurationIsValid
        | Rule::ElementDtypeIsImplemented
        | Rule::ElementDtypeIsMeasured
        | Rule::ArrayCutIsOfAConstant
        | Rule::ArrayPlaceIsInTheWidth
        | Rule::ArrayCutKeepsItsDtype
        | Rule::PlaceIsNotAStruct
        | Rule::ArraysMeetAtOneWidth
        | Rule::PatternIsValid
        | Rule::RangeIsValid
        | Rule::ReplacementValuesMatchInNumber
        | Rule::DecimalScaleIsInRange
        | Rule::EwmDecayIsValid
        | Rule::EwmKeyMatchesTheValues
        | Rule::HolidaysAreAListOfDates
        | Rule::IntegerBaseFitsThirtyTwoBits
        | Rule::RollingKeyMatchesTheValues
        | Rule::RollingMinSamplesFitsTheWindow
        | Rule::RollingValuesAreNotAStruct
        | Rule::StrptimeDtypeIsATime
        | Rule::TimeFormatIsReadable
        | Rule::MomentsShareAZone
        | Rule::NanosecondMomentIsHeld
        | Rule::NanosecondMomentHasAYear
        | Rule::SampleTakesNOrAFraction
        | Rule::SeedIsUnsigned
        | Rule::JsonPathIsValid
        | Rule::FieldIsOfTheStruct
        | Rule::FieldNamesFitTheStruct
        | Rule::GroupedNamesAreDistinct
        | Rule::IsInTakesAList
        | Rule::OneColumnIsNeeded
        | Rule::ParameterTakesOneValue
        | Rule::StructArithmeticNeedsNumbers
        | Rule::StructIsFilledForwardOrBackward
        | Rule::TimeZoneIsValid
        | Rule::ToStructNamesAreDistinct
        | Rule::TypedListElementsFitTheirDtype
        | Rule::TypedListIsGivenAListDtype
        | Rule::TypedListMeetsOneDtype
        | Rule::ValuesMeetInCount
        | Rule::WeekMaskHasABusinessDay
        | Rule::WeekMaskIsSevenFlags
        | Rule::WindowInputIsNotCounted
        | Rule::WindowInputIsNotWidened
        | Rule::WrittenNamesAreDistinct
        | Rule::ZfillWidthFits => false,
    }
}

fn is_integer_or_float(dtype: &Dtype) -> bool {
    // Polars materializes numeric placeholders before returning a projected schema.
    matches!(
        dtype,
        Dtype::Int8
            | Dtype::Int16
            | Dtype::Int32
            | Dtype::Int64
            | Dtype::Int128
            | Dtype::UInt8
            | Dtype::UInt16
            | Dtype::UInt32
            | Dtype::UInt64
            | Dtype::UInt128
            | Dtype::Float16
            | Dtype::Float32
            | Dtype::Float64
    )
}

fn nesting_level(mut dtype: &Dtype) -> usize {
    let mut level = 0;
    while let Dtype::List(element) | Dtype::Array(element, _) = dtype {
        level += 1;
        dtype = element;
    }
    level
}

/// What is wrong with the template `format` writes where it is given `arguments` expressions, in
/// words, or none where it is a template of the call: a `{}` place for each expression and no other
/// place, a brace written as itself being doubled. Polars refuses a place that has no expression, an
/// expression that has no place and a brace that opens or closes nothing when it builds the call. A
/// place with anything between its braces is not offered: Polars reads and runs one that holds a
/// number, a name or a specification, as `{0}`, `{name}` and `{:.2f}`, and refuses one that holds other
/// text, as `{ }` and `{a b}`, which the words say alike.
#[must_use]
pub fn format_refusal(template: &str, arguments: usize) -> Option<String> {
    let mut places = 0_usize;
    let mut characters = template.chars().peekable();
    while let Some(character) = characters.next() {
        match (character, characters.peek()) {
            ('{', Some('{')) | ('}', Some('}')) => {
                characters.next();
            }
            ('{', Some('}')) => {
                characters.next();
                places += 1;
            }
            ('{', _) => {
                return Some(if characters.any(|later| later == '}') {
                    "a place that holds anything between its braces is not offered: write `{}` \
                     for each expression"
                        .to_owned()
                } else {
                    "a `{` opens a place that is never closed: write `{{` for the brace itself"
                        .to_owned()
                });
            }
            ('}', _) => {
                return Some(
                    "a `}` closes a place that was never opened: write `}}` for the brace itself"
                        .to_owned(),
                );
            }
            _ => {}
        }
    }
    (places != arguments).then(|| {
        format!(
            "the template has {places} `{{}}` places and the call is given {arguments} expressions"
        )
    })
}

/// Whether Polars casts a value of the dtype `result` to a `Boolean`, as a `having` does to keep a
/// group or not: a `Boolean`, a number, or null. A dtype with no class is not one of them.
fn casts_to_boolean(result: &ResultDtype) -> bool {
    use Representative as R;
    matches!(
        result.class(),
        Some(
            R::Boolean
                | R::Null
                | R::Int8
                | R::Int16
                | R::Int32
                | R::Int64
                | R::Int128
                | R::UInt8
                | R::UInt16
                | R::UInt32
                | R::UInt64
                | R::UInt128
                | R::Float16
                | R::Float32
                | R::Float64
                | R::Decimal
        )
    )
}
