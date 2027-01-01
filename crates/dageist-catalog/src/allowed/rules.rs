//! The rules Polars does not hold, which the tables name.
//!
//! The tables record what Polars accepts, by running it. Some mistakes are not
//! found by running Polars on a few rows, or not by the table of the context
//! alone, so dageist holds them as named rules beside the catalogue. A line of
//! the context table says which rules govern it. The editor
//! applies a rule that forbids an entry before it reads the tables, so that the
//! rule's words explain the refusal, and the rules of how an expression ends to what
//! the tables say the expression gives. An end rule never stops an entry from
//! standing, since more methods may follow it; it only says whether the
//! expression may end there.

use dageist_engine_contract::{Dtype, Rule};

use super::categories::{categories_clash, clash_of};
use super::context::{Context, Nested, Outer};
use super::dtype::{Representative, ResultDtype, inner_struct, is_of_unknown_categories};
use super::spelling::{class_of_unknown_dtype, unknown_dtype, with_class_examples};
use super::table::{ResultLength, dtype_name};
use crate::call::Constant;
use crate::parsing::{
    forbids_base, forbids_nanoseconds_without_a_year, forbids_scale, has_an_offset,
};
use crate::{Decay, EXPR_ROLLING, TemporalParse, alpha_of};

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
        // Polars takes them as constants when it builds the expression, a difference within the
        // integer range among them: it refuses a column, a float literal without an integer dtype,
        // a String or a null, saying that the offset or the length must be a constant
        // integer, and panics where one applies another operator. A difference beyond the integer
        // range panics in a build that checks overflow and wraps to the other edge of the range
        // in a release build; the rule refuses it in both, as no constant the literals say.
        Rule::ArrayCutIsOfAConstant => {
            "`n`, `offset` and `length` of `arr.head`, `arr.tail` and `arr.slice` with `as_array=True` must be integer constants: an integer literal, a literal with an integer dtype, a cast of one to an integer dtype, or a difference of them. Write an integer literal, or set `as_array=False`."
        }
        // Polars refuses an integer literal index out of bounds at schema resolution, as get(3) and
        // get(-4) of an Array of width 3.
        Rule::ArrayPlaceIsInTheWidth => {
            "`index` of `arr.get` must be within the width of the `Array`. Use an index within it, or set `null_on_oob=True`."
        }
        // Polars builds the slice from the Arrow values alone (`unary_kernel` in `array_slice`),
        // so the column has the dtype that the values are stored as, at every depth, where the
        // schema says the inner dtype: in the in-memory and the streaming engine, of a table with
        // no rows too. The rule goes when the Polars that dageist builds keeps the inner dtype
        // (#831).
        Rule::ArrayCutKeepsItsDtype => {
            "`arr.head`, `arr.tail` and `arr.slice` with `as_array=True` do not take an `Array` whose inner dtype is or holds, at any depth, `Date`, `Datetime`, `Duration`, `Time`, `Decimal`, `Categorical`, `Enum`, `Map` or an extension dtype. Set `as_array=False`, or cast the inner dtype."
        }
        // Polars' linear kernel gives an `Array` back as it is stored (`to_physical_repr` in
        // `interpolate_linear`), at every depth, where the schema says the dtype it had. Its
        // in-memory engine gives that column with no error, of a table with no rows too; its
        // streaming engine panics where the column holds a null and gives the dtype of the schema
        // where it holds none. Polars keeps the dtype of an extension dtype that an `Array` holds
        // with no `List` or `Struct` between, but dageist holds no dtype that such a type is
        // stored as, so it is refused there too. The rule goes when the Polars that dageist builds
        // keeps the dtype (#846).
        Rule::ArrayInterpolateKeepsItsDtype => {
            "Linear `interpolate`, also as `LazyFrame.interpolate` runs it, does not take an `Array` whose inner dtype is or holds, at any depth, `Date`, `Datetime`, `Duration`, `Time`, `Decimal`, `Categorical`, `Enum`, `Map` or an extension dtype. Cast the inner dtype, or interpolate other columns only."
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
            "This method takes `List` or `Array` of integers, floats, `String`, `Boolean`, `Binary`, `Categorical`, `Enum`, `Date`, `Datetime` or `Struct` only. Cast the inner dtype to one of them."
        }
        // Polars puts the values of such a call in one dtype, field by field, and errs, panics or
        // gives another dtype than it plans by what the fields and the rows are (#891).
        Rule::NestedStructsShareFields => {
            "A `List` or an `Array` of `Struct` is combined with `Struct` values of the same fields and with nulls. Give every other value those fields in a step before."
        }
        // Polars gives other values than the cast names: `Series::cast_with_options` puts the
        // inner dtype of the values in place of the `Null` of a `List` of `Null`, and casts the
        // elements of a list so at every depth; `Binary` cast to a `List` of `Enum` holds its
        // bytes as `UInt8`; and a cast of a `Struct` to a dtype other than `String`, or of a
        // `List` or an `Array` of `Struct`, casts each field in the place of the `Struct`. Its
        // in-memory engine gives those rows with no error or refuses the cast, and its streaming
        // engine panics on some of them.
        Rule::CastGivesTheNamedDtype => {
            "A cast must give values of the dtype that it names, so it takes no `List` or `Array` of other values to a `List` of `Null`, no `Binary` to a `List` of `Enum`, no `Struct` to a dtype other than `String`, and a `List` or an `Array` of `Struct` to `String` values only. Cast to the dtype of the values, or read the fields of a `Struct` first."
        }
        // A run asks its rules by the dtypes that it looks up apart from the step, and a lookup
        // can be refused where Polars takes the part in its place, so that no rule is asked.
        Rule::DtypeOfEachValueIsRead => {
            "A step with a part that dageist cannot tell from the document runs only where dageist can read from Polars the dtype of each value that a call follows or is given, and it cannot read this one. Compute the value in a step of its own, as with `with_columns`, and read its column here."
        }
        Rule::ElementOnlyInABody => {
            "`pl.element()` is allowed only in a body, such as the `expr` of `list.eval` or the `aggregate_function` of `pivot`. Read a column with `pl.col` elsewhere."
        }
        Rule::BodyGivesOneColumn => {
            "The body of `list.eval`, `list.agg`, `list.filter`, `arr.eval`, `arr.agg` or `cumulative_eval` must give one column. Read one column, or one field of a `Struct`, in it."
        }
        // Polars evaluates such a body once for each element, in the in-memory and the streaming
        // engine. For `list.agg`, in a group or a window, it reads memory that nothing wrote. For
        // `arr.agg` and `arr.eval` with `as_list`, it panics where an array is not null. The walk
        // judges the body as written, and the engine also checks the plan of the step, as Polars
        // converts it and as Polars optimizes it. For `cumulative_eval` with `min_samples=0`, a
        // body that reads nothing of the prefix gives one value for the whole column, in
        // the in-memory and the streaming engine.
        Rule::AggregatedBodyIsNoConstant => {
            "The body of `list.agg`, `arr.agg`, `arr.eval` with `as_list=True` or `cumulative_eval` with `min_samples=0` must not be one that Polars makes constant, or may make constant by its structure, and then does not evaluate once for each sub-list, sub-array or prefix. Aggregate the elements or read a column, and compare a count, or an aggregation with a connected value or a null, after the call."
        }
        // Polars refuses another body at schema resolution, in the in-memory and the streaming
        // engine, on a table with rows and on an empty one.
        Rule::ArrayEvalBodyIsLengthPreserving => {
            "Without `as_list=True`, the body of `arr.eval` must be length-preserving by its calls, as Polars plans it: an aggregation, a literal, a filter or a slice is refused, even where it keeps the number of values. Give `as_list=True` or use `arr.agg` for such a body."
        }
        // Polars refuses another dtype at execution, in the in-memory and the streaming engine,
        // and takes it on a table with no rows.
        Rule::ListFilterPredicateIsBoolean => {
            "The predicate of `list.filter` must be `Boolean`. Cast it to `Boolean`, or compare it with a value."
        }
        Rule::ColumnInABodyMeetsTheRows => {
            "A body that reads a column needs one value for each row from the value it follows. In `agg`, `having` and `over`, give that as an expression that starts from a column, from a function that reads a column row by row or from a condition of which a value does, or as `pl.lit` or a connected value followed by nothing but casts, aliases and renaming `name` methods: an aggregation and a count of values are refused there. Elsewhere, a count of values is refused unless the most it can give is one. Aggregate or count after the call, or read no column in the body."
        }
        Rule::RollingStandsInNoElementBody => {
            "The body of `list.eval`, `list.agg`, `list.filter`, `arr.eval`, `arr.agg` or `cumulative_eval` must hold no `rolling`, which takes its windows from an index column of a table, where a body reads the values of one sub-list, sub-array or prefix. Use a `rolling_*` method, such as `rolling_sum`."
        }
        Rule::ArgSortByNamesItsFirstKey => {
            "In a body, the first expression of `arg_sort_by` must end with an `alias` or be one column by its name: Polars takes the name of the result from it, and neither the element nor a field gives it one. Give that expression an `alias`."
        }
        // Python refuses none, several, or one out of range before Polars is asked, and computes
        // `alpha` from the one given.
        Rule::EwmDecayIsValid => {
            "`ewm_mean`, `ewm_std`, `ewm_sum` and `ewm_var` take exactly one of `com >= 0`, `span >= 1`, `half_life > 0` and `0 < alpha <= 1`. Set one and remove the others."
        }
        // Polars refuses an index out of bounds when it resolves the schema, whatever the rows.
        Rule::FieldIndexIsInTheStruct => {
            "`struct[index]` must give an index of a field of the `Struct`: from `-n` to `n - 1` for a `Struct` of `n` fields."
        }
        // Polars refuses a name that is not a field, as one renamed or dropped before.
        Rule::FieldIsOfTheStruct => {
            "`struct.field`, `struct.drop` and `pl.field()` must name a field of the `Struct`. Name one of its fields, or set `strict=False` on `struct.drop`."
        }
        // Polars refuses another number of names, and two fields of one name.
        Rule::FieldNamesFitTheStruct => {
            "`struct.rename_fields` and `arr.to_struct` take one name per field, and the fields of a `Struct`, the items of `struct.eval` and `struct.with_fields` included, must have distinct names. Give one distinct name per field."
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
        // Polars or Python makes these functions, and a field of `pl.struct` given by name, with an
        // alias: `arg_sort_by` gets it from Polars' own Rust function.
        Rule::AliasIsNoJoinKey => {
            "A join key or a `join_where` predicate must not hold `alias`, nor what adds one: `pl.row_index`, `pl.ones`, `pl.zeros`, `pl.date`, `pl.time`, `pl.cum_sum_horizontal`, `pl.arg_sort_by` or a field of `pl.struct` given by name. Add the column with `with_columns` in a step before the join, rename it with a `name` method, or remove the alias from a predicate."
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
            "A `filter` or `join_where` predicate must be `Boolean`. Cast it to `Boolean`, or compare it with a value."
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
        // Python refuses the two together before Polars is asked, whatever the strings and the
        // rows.
        Rule::OverlappingIsNotLeftmost => {
            "`str.extract_many`, `str.find_many` and `bin.find_many` take not both `overlapping=True` and `leftmost=True`. Set one and remove the other."
        }
        // Polars refuses another length at execution with "can't broadcast Series", whether the
        // table has rows or not, in the in-memory and the streaming engine, before it looks for a
        // null. A null list literal on either side gives null first. Where either is an expression,
        // the rows decide its length, and the rule leaves it to Polars.
        Rule::ReplacementListMeetsThePatterns => {
            "Where `patterns` and `replace_with` of `str.replace_many` are list literals, `replace_with` must be one string or as long as `patterns`. Give one replacement, or one per pattern."
        }
        // Polars refuses a null in either list at execution, in the in-memory and the streaming
        // engine. It accepts a single null replacement beside empty patterns, which broadcasts to
        // zero patterns, and gives null where either is a null list literal. Where either is an
        // expression, the rows decide, and the rule leaves it to Polars.
        Rule::ReplacementListsHoldNoNull => {
            "Where `patterns` and `replace_with` of `str.replace_many` are list literals, they must hold no null. Remove the null, or replace it with a string."
        }
        // Polars folds such a call into a literal named by an alias, which a join key may not hold.
        Rule::FoldedFunctionIsNoJoinKey => {
            "A join key or a `join_where` predicate must not hold `pl.datetime` or `pl.duration` of literals only. Read a column in one of its arguments, or add the column with `with_columns` in a step before the join."
        }
        // Polars plans such a `group_by` from a table pruned to no column and sizes the window
        // from it: with the window in an aggregation or a `having` predicate and more groups than
        // rows it reads out of bounds, in its in-memory engine and its streaming engine, and the
        // process ends with a signal, a segmentation fault among them, or the group by gives its
        // groups, by what the memory holds, which differs by build profile and from run to run;
        // with the window as a key it gives the window's value once and uninitialized memory for
        // the rest (Python Polars 2.2.0). The engine asks Polars' own expression
        // analysis, against the table the step reads, whether each key, predicate and aggregation
        // reads a column and whether each key is a scalar.
        Rule::GroupWindowReadsTheTable => {
            "A `group_by` whose keys, `having` predicates and aggregations read no column takes a window function (`over`) only where every key is a scalar. Use a key or an aggregation that reads a column."
        }
        // Where no key reads the table (a column, a selector, `pl.len()`, a window function or a
        // rolling window over its rows, or a field of a `Struct`) and a key is not a scalar (such
        // as `int_range`, `repeat` or `linear_space`), Polars' streaming engine sizes the groups
        // from a column of a table pruned to no column and panics on
        // `input_schema.get_at_index(0).unwrap()`
        // (`crates/polars-stream/src/physical_plan/lower_group_by.rs:1244`, Python Polars 2.2.0)
        // where the finish reads no column either, as `len` does; `agg` with an aggregation of a
        // column, of a literal or with none is planned without the panic.
        // The engine asks Polars' own expression analysis of each key, against the table the step
        // reads, whether it reads the table and whether it is a scalar; a key Polars cannot
        // resolve is not a scalar. A window function among the keys is
        // `group-window-reads-the-table`'s.
        Rule::GroupKeysDependOnTheTable => {
            "A `group_by` finished by `len` needs a key that reads the table, or keys that are all scalars. Use a key that reads a column, or add the values in a step before the `group_by`."
        }
        // A key is named by the column it reads or its `alias`, an aggregation likewise; Polars
        // refuses two of one name, as a key and an aggregation of the same column are.
        Rule::GroupedNamesAreDistinct => {
            "The output columns of a grouping must have distinct names: keys, aggregations and, in a window grouping, the index column and the bounds of the windows. Rename one with `alias`."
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
        // Polars reads `bins` as a `Float64` column and unwraps a cast of a string that reads as no
        // numeric value and of a `Struct`, so that it panics at execution in the in-memory and the
        // streaming engine where the bins hold such a value or are a literal of one. It takes a
        // column of bins that holds no value, as on a table with no rows, so that the rule is
        // stricter than Polars there, as it is for strings that read as numeric values.
        Rule::HistBinsAreNoStringOrStruct => {
            "`bins` of `hist` takes no `String` or `Struct` expression. Cast `bins` to a numeric dtype, or give a list of edges."
        }
        // Python types a list as its `Series` does, which refuses a float in a list whose first
        // element is an integer, and Polars refuses a null and edges that do not increase as
        // `Float64` at execution, whatever the rows, in the in-memory and the streaming engine.
        Rule::HistBinsIncrease => {
            "`bins` of `hist` written as a list must hold no null, increase as `Float64`, and hold no float where the first edge is an integer. Correct `bins`."
        }
        // Polars refuses both at execution, whatever the rows, in the in-memory and the streaming
        // engine.
        Rule::HistTakesBinsOrABinCount => {
            "`hist` takes `bins` or `bin_count`, and not both. Remove one of them."
        }
        // Polars refuses another dtype at schema resolution, whether the table has rows or not and
        // whatever the receiver is, in the in-memory and the streaming engine: a literal without an
        // explicit dtype, a null and an empty list literal, a List(Null), among them. A null among
        // the dates is for the rows to decide.
        Rule::HolidaysAreAListOfDates => {
            "`holidays` must be of dtype `List(Date)`. Cast it to `List(Date)`, or give a list literal of dates."
        }
        // Polars deprecates other nested as deeply as the expression, as a column of its own dtype
        // is, as ambiguous (pola-rs/polars#22149), and panics on one value looked up in another.
        Rule::IsInTakesAList => {
            "`other` of `is_in` must be a `List` or `Array` one level deeper than the expression. Implode it, or give a list literal."
        }
        // Polars refuses another number of values at execution, in the in-memory and the streaming
        // engine, "aggregation 'item' expected a single value". A count that the arguments fix, as
        // of `head(0)` or a range of four values, is refused whatever the rows.
        Rule::ItemTakesOneValue => {
            "`item` takes exactly one value, or none with `allow_empty=True`. Reduce the expression to one value, as `first` does."
        }
        // Polars refuses the repeated pair; a name repeated on one side, paired with keys of
        // distinct names, is taken.
        Rule::JoinKeyNamesAreNotRepeated => {
            "A join must not pair the same two key names twice. Remove the repeated pair, or add a renamed column with `with_columns` in a step before the join."
        }
        // Polars takes such a predicate, whose rows can depend on `how`, its engine and the thread
        // count, as the variant of the rule says.
        Rule::JoinWherePredicateIsElementwise => {
            "A predicate of `join_where` must be elementwise: it may not aggregate, sort, filter or explode values, nor read other rows. Compute such a value with `with_columns` in a step before the join, or filter the rows in a step after it."
        }
        // Polars refuses a selection in a predicate at schema resolution, "not allowed in this
        // context/location".
        Rule::JoinWherePredicateIsNoSelection => {
            "A predicate of `join_where` must not select columns, as `pl.first()`, `pl.nth`, `pl.all()`, `pl.exclude`, a pattern, `pl.col` of several names, `struct.unnest` and a field by its index do. Write `pl.col` of one name, or `struct.field` of one name, for each column."
        }
        // Polars refuses a `join_where` of no predicate at schema resolution, "expected join
        // keys/predicates".
        Rule::JoinWhereTakesAPredicate => {
            "`join_where` takes at least one predicate. Add one over a column of each table, or use `join` with `how=\"cross\"` for every pair of rows."
        }
        // Polars refuses a key whose length depends on the data, as `head`, `filter` and
        // `drop_nulls` give, as of another length.
        Rule::KeptOrderNeedsKeysOfTheRows => {
            "With `maintain_order=True`, a `group_by` key must be a scalar or as long as the table. Use a column, or set `maintain_order=False`."
        }
        // Python refuses a list of another length and a null in it before Polars is asked, for
        // `reverse` of `top_k_by`, `bottom_k_by` and the steps `top_k` and `bottom_k`, and
        // `descending` and `nulls_last` of `arg_sort_by`, `sort_by` and the step `sort`, in the
        // in-memory and the streaming engine, whether the table has rows or not.
        Rule::KeyFlagsAreOneForEachKey => {
            "`descending`, `nulls_last` and `reverse` must each be one Boolean, or a list of one Boolean per key with no null. Give one per key, or a single Boolean."
        }
        // Polars refuses an empty list at execution, whether the table has rows or not; the
        // streaming engine panics instead where keep is any or first.
        Rule::UniqueKeysAreNotEmpty => {
            "`unique` must be given at least one key column, which an empty `subset` and a selection of no column do not give. Name a column, or remove `subset` to compare every column."
        }
        // Python refuses a bare int, float or bool before Polars is asked, whether the table has
        // rows or not; it reads a string as a column name and a literal with an explicit dtype as
        // an expression.
        Rule::UniqueKeyIsNotABareValue => {
            "An integer, float or Boolean literal given as a key in `subset` of `unique` must have an explicit dtype. Give it one, as `pl.lit(1, dtype=pl.Int64)` does, or use a column."
        }
        // Polars refuses another pair of dtypes at schema resolution, whatever the rows, in the
        // in-memory and the streaming engine.
        Rule::MatchedColumnCastsToItsDtype => {
            "`match_to_schema` casts a column to the dtype of `schema` only from `Null`, between a naive and a `UTC` `Datetime` of one time unit, or under `upcast`: to an integer that holds every value of the column's dtype (`integer_cast`), or to a wider float (`float_cast`). It casts a `List` column by its inner dtype in the same cases. Give the column's dtype in `schema`, set `integer_cast` or `float_cast` to `upcast`, or cast the column in a step before."
        }
        // Polars refuses a column of `schema` that the table lacks at schema resolution under
        // `missing_columns` `raise`.
        Rule::SchemaColumnsAreInTheTable => {
            "`match_to_schema` refuses a column of `schema` that the table lacks. Set `missing_columns` to `insert`, or remove the column from `schema`."
        }
        // Polars refuses a column of the table that `schema` lacks at schema resolution under
        // `extra_columns` `raise`.
        Rule::TableColumnsAreInTheSchema => {
            "`match_to_schema` refuses a column of the table that `schema` lacks. Set `extra_columns` to `ignore`, or add the column to `schema`."
        }
        // Polars refuses a name that the table lacks at execution, in the in-memory and the
        // streaming engine, whether the table has rows or not.
        Rule::FirstSortedColumnIsInTheTable => {
            "`set_sorted` marks the first column it names as sorted, so the table must have that column. Give a column of the table as the first name, or remove the step."
        }
        // Python refuses both, and neither, before Polars is asked, in the expression method and
        // the frame method alike; a `limit` alone is neither.
        Rule::FillNullTakesAValueOrAStrategy => {
            "`fill_null` takes exactly one of `value` and `strategy`. Set one and remove the other."
        }
        // Python refuses it beside another strategy or a value before Polars is asked, in the
        // expression method and the frame method alike.
        Rule::FillNullLimitNeedsADirection => {
            "`limit` of `fill_null` requires `strategy` `forward` or `backward`. Set `strategy` to one of them, or remove `limit`."
        }
        // Python refuses both and neither before Polars is asked, whatever the rows, in the
        // in-memory and the streaming engine, whether the table has rows or not; signed=None is not
        // set, so signed=None beside a dtype is a call of the dtype alone.
        Rule::ReinterpretTakesSignedOrADtype => {
            "`reinterpret` takes exactly one of `signed` and `dtype`. Set one and remove the other."
        }
        // Polars 2.2.0 panics on no dimension at schema resolution and refuses a negative one after
        // the first there, in the in-memory and the streaming engine, whether the table has rows or
        // not. It multiplies the dimensions unchecked: a product past what its index holds wraps in
        // a release build, where making the arrays panics or refuses it, and panics in a debug
        // build. With no values it makes as many rows and sub-arrays as the dimensions before a
        // zero multiply to, so that the dimensions alone size the column. The bound on a product is
        // the limit of a range, and stricter than Polars on a column of no value, which it gives no
        // rows in a shape such as `(-1, 65536, 65536)`.
        Rule::ReshapeDimensionsAreValid => {
            "`dimensions` of `reshape` must hold at least one dimension, no negative one after the first, and no leading part whose product is `> 4294967295`. Correct `dimensions`."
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
        Rule::CategoriesAreTheSame => {
            "Two `Categorical` or `Enum` values that are put in one dtype, compared or joined must have the same categories. Cast one of them to `String`, or to the dtype of the other."
        }
        Rule::EnumLiteralIsACategory => {
            "A string literal that is cast to an `Enum` must be one of its categories. Write a category, or cast the `Enum` to `String`."
        }
        Rule::EnumFillTakesNoStringLiteral => {
            "`fill_null`, `coalesce` and a `shift` of a list take no `String` literal where an `Enum` is filled, because Polars plans another dtype than it gives. Write the literal with the `Enum` dtype, or cast the `Enum` to `String`."
        }
        Rule::ShiftFillMeetsTheShiftedDtype => {
            "`fill_value` of `shift` must have a supertype with the shifted dtype, which an integer or float literal without an explicit dtype lacks with a nested, `Binary`, `Categorical` or `Enum` dtype. Cast it to the shifted dtype, or remove it."
        }
        // Polars refuses another dtype at schema resolution, whether the table has rows or not; a
        // list literal of integers is Int64.
        Rule::GatherIndicesAreWholeNumbers => {
            "The indices of `gather` must be of an integer dtype. Cast them to an integer dtype such as `Int64`."
        }
        // Python refuses it as it builds the expression.
        Rule::ExcludeFollowsASelection => {
            "`exclude` must follow a selection of columns: `col`, `all`, `exclude`, `nth`, or `first` or `last` without names. Exclude the columns from the selection, before any other method."
        }
        // Polars refuses an empty list at schema resolution, whether the table has rows or not, in
        // the in-memory and the streaming engine.
        Rule::ExplodeTakesAColumn => {
            "`explode` must name at least one column in `columns` or `more_columns`. Name the columns to explode."
        }
        // Polars refuses another dtype at execution once the table has a row, in the in-memory and
        // the streaming engine; it accepts one on a table with no rows, which the rule refuses as
        // well.
        Rule::ExplodeTakesListsAndArrays => {
            "`explode` takes `List` or `Array` columns only. Cast the column to a `List`, or remove it from `columns` or `more_columns`."
        }
        // Polars refuses another dtype at schema resolution, whether the table has rows or not, in
        // the in-memory and the streaming engine.
        Rule::UnnestTakesStructs => {
            "`unnest` takes `Struct` columns only. Remove the column from `columns` or `more_columns`."
        }
        // A field may meet a column the step keeps, a field of another Struct it unnests, or either
        // once separator is joined to it. Polars resolves the schema with the name once and refuses
        // it at execution, whether the table has rows or not, in the in-memory and the streaming
        // engine.
        Rule::UnnestFieldsMeetNoColumn => {
            "The output columns of `unnest` must have distinct names. Set `separator`, or rename one with `alias` in a step before."
        }
        // Polars folds the dtype of each column, in the order the step names them, into the
        // supertype of those before it, starting from Null. Polars 2.2.0 and its development branch
        // panic at schema resolution, whether the table has rows or not, in the in-memory and the
        // streaming engine, where they mean to refuse it with "failed to determine supertype".
        Rule::UnpivotValuesShareADtype => {
            "The columns `unpivot` turns into values must have a supertype; `Binary`, `Categorical` and `Enum` have one only with `String`, `Null` and their own dtype. Cast them to `String` in a step before."
        }
        // Python ignores `left_on` and `right_on` beside `on`, refuses one of the two alone,
        // and Polars refuses two lengths that differ, except where `how` is not `full` and the
        // second table has exactly as many columns as right keys are written, when Python gives
        // the first table back.
        Rule::UpdateKeysArePaired => {
            "`update` takes its keys in `on`, or in `left_on` and `right_on` with as many names in one as in the other. Give `on` alone, or both `left_on` and `right_on`, or no key to match the rows by row index."
        }
        // Polars refuses a repeated key of `on` or `right_on`, and takes one of `left_on` beside
        // two names of `right_on`. Python gives the first table back with no update where `how`
        // is not `full` and the second table has exactly as many columns as right keys are
        // written, before it joins by the keys.
        Rule::UpdateKeyNamesAreNotRepeated => {
            "`update` takes each key name once in `on`, `left_on` and `right_on`. Remove the name written twice."
        }
        Rule::UpdateColumnsShareADtype => {
            "A column that both tables of `update` hold needs a supertype of its two dtypes: `Binary`, `Categorical` and `Enum` have one only with `String`, `Null` and their own dtype, and two `Struct`s need the same field names. Cast one of the two columns in a step before."
        }
        // Python ignores `left_on`, `right_on`, `by_left` and `by_right` beside `on` and `by`, and
        // refuses a key given on one side only; Polars refuses `by` columns given on one side only
        // and two lengths that differ at schema resolution.
        Rule::AsofKeysArePaired => {
            "`join_asof` takes its key in `on`, or in both `left_on` and `right_on`, and its `by` columns in `by`, or in both `by_left` and `by_right` with as many names in one as in the other, or none. Give one of the two forms, with both sides."
        }
        // Polars refuses it at execution, with rows and without.
        Rule::AsofKeyIsOrdered => {
            "The key of `join_asof` must be numeric, temporal, `Boolean`, `String`, `Binary`, `Categorical` or `Enum`, not `Null`, `List`, `Array` or `Struct`. Cast the key in a step before."
        }
        // Without `by` Polars refuses such a key at execution, and with `by` it panics on it.
        Rule::AsofNearestNeedsADistance => {
            "`strategy=\"nearest\"` of `join_asof` needs a numeric, temporal or `Enum` key, because a `Boolean`, `String`, `Binary` or `Categorical` key has no distance. Use `backward` or `forward`, or cast the key in a step before."
        }
        // Polars refuses a number beside any other key at execution, panics on a duration string
        // beside a key that is not temporal, and the in-memory engine ignores a number beside a
        // `Categorical` key.
        Rule::AsofToleranceFitsTheKey => {
            "A numeric `tolerance` needs a numeric, temporal or `Enum` key, and a duration string a `Date`, `Datetime`, `Duration` or `Time` key. Write a `tolerance` of the key's distance, or remove it."
        }
        // Polars takes the absolute value of a negative one and reads a Boolean as 1 or 0.
        Rule::AsofToleranceIsADistance => {
            "`tolerance` of `join_asof` must be an integer or a float that is not negative, below `2^128` beside a key that is no float, or a duration string. Write the largest distance of two matched keys as one of these."
        }
        // Polars compares the stored integers of the key, so a tolerance of 2 is 0.02 at scale 2.
        Rule::AsofToleranceIsNotScaled => {
            "Polars reads a numeric `tolerance` beside a `Decimal` key in units of the key's scale, so the key must have a scale of 0. Cast the key to a float or an integer in a step before, or remove `tolerance`."
        }
        // The in-memory engine refuses an empty list on a table with rows, the streaming engine
        // ignores it.
        Rule::AsofByIsNotEmpty => {
            "`by`, `by_left` and `by_right` of `join_asof` must name at least one column. Name the columns, or remove the parameter."
        }
        // Polars has no grouping of one nested column.
        Rule::AsofByColumnIsNotNestedAlone => {
            "The single `by` column of `join_asof` must not be a `List`, an `Array` or a `Struct`. Name a column of another dtype, such as a field of the `Struct` after `unnest`."
        }
        // Polars selects the names of each side, and refuses one selected twice beside two names.
        Rule::AsofByNamesArePairedOnce => {
            "A name that `by_left` or `by_right` writes twice must be paired with the same name each time. Remove the name written twice."
        }
        // Polars compares the stored numbers, so that an `Int32` matches a `Date`.
        Rule::AsofByColumnsShareADtype => {
            "Each pair of `by` columns of `join_asof` must have one dtype. Cast one of the two columns in a step before."
        }
        // Polars refuses a name that is a column, whether the step reads it in on or index or not,
        // at schema resolution, whether the table has rows or not, in the in-memory and the
        // streaming engine.
        Rule::UnpivotNamesMeetNoColumn => {
            "`variable_name` and `value_name` of `unpivot`, `variable` and `value` by default, must differ from each other and from every column of the table. Set them to new names."
        }
        // An aggregation beside a column, a method whose length depends on the data, such as `head`
        // or `filter`, or `explode` and `list.explode`, are refused unless an aggregation follows.
        // Polars plans `lower_bound` and `upper_bound` as literals and drops what they follow, so
        // they are no aggregation here. A literal is taken as Polars takes it: a `Float16` or
        // `Boolean` literal, and a float that does not cast exactly, are kept.
        Rule::KeyIsElementwise => {
            "A join key, or the key of `over` in `agg` or `having`, must be elementwise, compare no column with null or a literal its dtype cannot hold, and `replace` with no column. Add the column with `with_columns` in a step before."
        }
        // Polars refuses a key of one value beside many, of many beside one, and of zero values
        // beside any as of another length, in the in-memory and the streaming engine, whether the
        // table has rows or not, and takes a key of the expression's length. A key whose length
        // depends on the data, not known to equal the expression's, is refused too.
        Rule::KeyMatchesTheValues => {
            "`by` of `ewm_mean_by`, `ewm_sum_by` and `interpolate_by` must be as long as the expression it follows. Use a column of the same table, or an expression of the same length."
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
            "In `agg`, `having` or a `pivot` aggregate, `old` and `new` of `replace` and `replace_strict` of a literal never take values read from the group or an aggregation; other parameters take them where an aggregation follows. Use a column."
        }
        // Polars builds the set to look in as a Series of the dynamic dtype, which it cannot build,
        // and panics, where the expression is made of literals; the literals fall back to Int32,
        // beside which another integer dtype is refused, or panics where group_by or over evaluates
        // it in the in-memory engine. A repeat of such a literal, and the calls that keep a list,
        // are such a list too.
        Rule::LookupListIsTyped => {
            "A list of integer or float literals without an explicit dtype given to `is_in` must have one where the expression is a literal or an integer other than `Int32`. Give the list a dtype, or cast the column to `Int32`."
        }
        // Python refuses both before Polars is asked, even where both are 0, in the expression
        // method and the list method alike; neither gives n=1, and a null literal counts as given.
        Rule::SampleTakesNOrAFraction => {
            "`sample` and `list.sample` take not both `n` and `fraction`. Set one and remove the other."
        }
        // Python passes the seed to Polars as UInt64 and refuses a negative literal before Polars
        // is asked, for hash, rank, rolling_rank, rolling_rank_by, sample, list.sample and shuffle,
        // whatever the values and the engine, whether the table has rows or not.
        Rule::SeedIsUnsigned => {
            "`seed` must be an integer `>= 0`. Set `seed` to such an integer, or remove it."
        }
        // Polars' writer of JSON has no case for `Binary` and panics on it at execution, in the
        // in-memory and the streaming engine, of a table with no rows too in a `select`.
        Rule::JsonEncodeTakesNoBinary => {
            "`struct.json_encode` does not take a value that holds `Binary`, at any depth. Cast the `Binary` to `String`, or leave it out."
        }
        // Polars compiles the path before it reads a row and refuses one it cannot compile, whether
        // the table has rows or not, in the in-memory and the streaming engine. A string that is
        // not JSON, or has no value at the path, gives null.
        Rule::JsonPathIsValid => {
            "`json_path` of `str.json_path_match` must be a valid JSON path, such as `$.a` or `$[0]`. Correct it."
        }
        // Polars has no bound of the dynamic dtype it keeps such a literal in, and refuses it at
        // schema resolution, whatever the values, in the in-memory and the streaming engine,
        // whether the table has rows or not.
        Rule::BoundNeedsADtype => {
            "An integer or float literal, or an expression of such literals, followed by `lower_bound` or `upper_bound` must have an explicit dtype. Give it one, as `pl.lit(1, dtype=pl.Int64)` does, or use a column."
        }
        // Polars' type coercion finds no dtype for a dynamic literal and a `Null`, a
        // `Categorical`, an `Enum` or a `Binary`, nor for a float one and a `Boolean`: it casts
        // neither operand, and the kernel of floor division (`int_div_series`) borrows the divisor
        // as a Series of the dtype that the literal falls back to, which panics, in the in-memory
        // and the streaming engine, on a table with rows and on an empty one. A null given the
        // dtype Null, or made of such nulls, is such a null too. A typed literal beside a
        // `Categorical`, an `Enum` or a `Binary` is refused at schema resolution. The `Boolean`
        // divisor of a float literal goes when the Polars that dageist builds casts it (#723).
        Rule::OpenNumberFloorDivisorBecomesNumeric => {
            "`floordiv` and `truncdiv` of an integer or float literal without an explicit dtype, or of an expression of such literals, take no `Null`, `Categorical`, `Enum` or `Binary` divisor, and a float literal takes no `Boolean` one. Use a numeric divisor; for a `Null` or a `Boolean` divisor, you can also give the literal that you divide an explicit dtype, as `pl.lit(1, dtype=pl.Int64)` does."
        }
        // At schema resolution Polars gives the shift the shifted dtype and builds the fill as
        // another; the streaming engine panics where it reads the fill, in some contexts only, so
        // the rule holds in every context.
        Rule::MomentIsNotShiftedInAnOpenNumber => {
            "An integer or float literal, or an expression of such literals, given as `fill_value` of `shift` on a `Date`, `Datetime`, `Duration` or `Time` expression must have an explicit dtype. Give it one, or remove `fill_value`."
        }
        // Polars takes the Struct as the bound of the literal through a kernel that borrows the
        // literal's Series from it, and panics, in the in-memory and the streaming engine, where
        // the literal is numeric; it refuses the clip of a String, Boolean or null literal.
        Rule::StructIsNoBoundOfALiteral => {
            "`clip` of a literal does not take a `Struct` as `lower_bound` or `upper_bound`. Clip a field with `struct.field`, or clip a column."
        }
        // Polars fills the `Struct` with a `Struct` of the literal: its streaming engine panics
        // where the filled `Struct` is a `group_by` key, and Polars refuses the cast of the literal
        // to a `String` field.
        Rule::StructKeyIsNotFilledWithANumber => {
            "An integer or float literal without an explicit dtype, or an expression of such literals, given as `value` of `fill_null` on a `Struct` `group_by` key must have an explicit dtype. Give it one, as `pl.lit(1, dtype=pl.Int64)` does."
        }
        // Python passes the scale to Polars as an unsigned integer and refuses a negative one
        // before Polars is asked; Polars refuses a scale above 38, the precision of the Decimal it
        // makes, whether the table has rows or not, in the in-memory and the streaming engine.
        Rule::DecimalScaleIsInRange => {
            "`scale` of `str.to_decimal` must be `0 <= scale <= 38`. Set `scale` to an integer in that range."
        }
        // Polars casts the base to UInt32 strictly and parses a string in a base of 2 to 36
        // alone, in the in-memory and the streaming engine. A literal that is no `UInt32` it
        // refuses whether the table has rows or not. A base below 2 or above 36 it refuses when
        // it parses a string, whatever the string is, and takes where it parses none, as on a
        // table with no rows, which the walk refuses all the same.
        Rule::IntegerBaseIsInRange => {
            "`base` of `str.to_integer`, given as a literal, must be `2 <= base <= 36`. Set `base` to an integer in that range."
        }
        // Python reads the dtype to choose among str.to_date, str.to_datetime and str.to_time, and
        // refuses another before Polars is asked.
        Rule::StrptimeDtypeIsATime => {
            "`dtype` of `str.strptime` must be `Date`, `Datetime` or `Time`. Set it to one of them."
        }
        // Polars compiles such a format before it reads a row and refuses it whether the table has
        // rows or not, in the in-memory and the streaming engine. It compiles no format for a Time,
        // nor one with exact=False, whose strings the rows decide. `%k` and `%l` count as hours.
        Rule::TimeFormatIsReadable => {
            "A `format` for a `Date` or `Datetime` with `exact=True` must hold an hour and a minute directive together or neither, `%S` only with an hour, and `%I` or `%l` and `%p` or `%P` together or neither. Add what is missing."
        }
        // Polars parses the duration string at schema resolution and refuses one it cannot parse,
        // and each method refuses what it cannot use: a negative `every` of `dt.truncate` and
        // `dt.round`, a `window_size` that is not strictly positive, and a `Date` truncated or
        // rounded by days and hours together. A duration whose length Int64 nanoseconds cannot
        // hold is refused before Polars is asked, as Polars adds its amounts up unchecked.
        // A window grouping drops what is less than one time unit of its index, so that a row can
        // be in no window, and panics or does not end on an `every` of zero in that unit.
        // `Expr.rolling` reads its `period` and `offset` against its index column too. In a group
        // or a window Polars checks neither their unit nor the sign of the `period` there, so
        // that a window can hold other rows, or its length can wrap or make Polars panic.
        // `dt.round` of a naive or UTC Datetime divides by `every` in the time unit and panics at
        // execution where it is zero, so a zero length is refused there, and an `every` that is
        // not a literal, which may be zero. A zero length elsewhere, as `dt.offset_by("0d")`, is
        // allowed.
        Rule::DurationIsValid => {
            "A duration must be a valid duration string, such as `1d`, `2h30m` or `3i`, in bounds and accepted by its method, and `every` of `dt.round` on a naive or UTC `Datetime` must be a literal not 0 in the time unit: correct it. For `rolling` and `group_by_dynamic`, a duration must also be an integer count of the time unit of `index_column`, `every` and the `period` of `rolling` must be positive, and the `period` of `group_by_dynamic` must not be negative."
        }
        // Polars reads y as numeric and overflows its stack at execution where a row of the Struct
        // holds a value, which ends the process in the in-memory and the streaming engine, whatever
        // the fields; it panics where it unwraps the cast of a Struct given as x. A table with no
        // rows, and a Struct that is null in every row, give an empty result, which the rule
        // refuses as well.
        Rule::AngleIsNotOfAStruct => {
            "`arctan2` does not take a `Struct` as `y` or `x`. Apply it to a field, as `struct.field(\"a\")` does, or to another column."
        }
        // Polars finds no supertype of `Time` and a `Date` or a `Datetime`, and no `date_diff`
        // index of another dtype, and refuses `year`, `quarter`, `month`, `week` and `day` of
        // `Time` values, all at execution, in the in-memory and the streaming engine; a `Null` is
        // taken beside each.
        Rule::DateDiffTakesDatesOrTimes => {
            "`date_diff` takes two `Time` values, or two values that are each a `Date` or a `Datetime`, and counts `Time` values only in units shorter than a day. Cast one value, or count in `hour` or a shorter unit."
        }
        // Polars reads the width of the Array from the expression where the call is built, so it
        // refuses a column, a value it cannot read an integer of and a `UInt128`, in every build.
        // It reads a literal cast to an integer dtype, which dageist refuses: stricter by design.
        Rule::ArrayWidthIsALiteral => {
            "With `as_array=True`, `num_samples` of `linear_spaces` is the width of the `Array`: write an integer literal, or set `as_array` to `False`."
        }
        // Polars casts each bound to `Time` and unwraps the physical values of the cast, which of
        // a Struct are a Struct: it panics at execution, in the in-memory and the streaming engine,
        // where `time_range` gives an error. A table with no rows takes a Struct.
        Rule::TimeRangeBoundIsNoStruct => {
            "A bound of `time_ranges` must not be a `Struct`. Give a `Time`, or a field of the `Struct`, as `struct.field(\"a\")` does."
        }
        // Polars refuses Datetime or Duration of two time units, Decimal of two precisions, and a
        // literal without an explicit dtype beside another dtype at schema resolution, in the
        // in-memory and the streaming engine, whatever the values, whether the table has rows or
        // not. Arrays of two widths are joined into one as wide as both; the tables judge the other
        // dtypes.
        Rule::ConcatArrMeetsOneDtype => {
            "The expressions of `concat_arr` must have one inner dtype, time unit and `Decimal` precision, and a literal without an explicit dtype stands only beside such literals, all integers or all floats. Cast them to one dtype."
        }
        Rule::AlignSharedColumnsAreKeys => {
            "An `align` word of `how` takes a column of two tables or more only where every table has it, as a key of the alignment. Rename or remove the column in a step before, or add it to the tables that lack it."
        }
        Rule::AlignTakesACommonColumn => {
            "An `align` word of `how` takes tables that have a column in common, which it aligns their rows by. Give each table that column, or use another `how`."
        }
        Rule::ConcatCastsToTheSupertype => {
            "Each column must cast to its supertype in all the tables, which `how=\"vertical_relaxed\"` and `how=\"diagonal_relaxed\"` cast it to. Cast the column to a dtype of the other tables in a step before."
        }
        Rule::ConcatDecimalsAreOneDtype => {
            "A `Decimal` column must have one precision and scale in every table for `how=\"vertical\"` and `how=\"diagonal\"`, which cast it to those of the first table that has it and can round a value or give a null. Use `vertical_relaxed` or `diagonal_relaxed`, or cast the column in a step before."
        }
        Rule::ConcatTakesNoStrict => {
            "`concat` and `union` take no `strict`, which Polars deprecates (pola-rs/polars#27965). `how=\"horizontal\"` takes tables of one height; use `how=\"horizontal_extend\"` to pad a shorter table with nulls."
        }
        Rule::VerticalConcatColumnsMatch => {
            "`how=\"vertical\"` takes tables with the same column names in the same order. Select the columns in one order in a step before, or use `diagonal`, which matches columns by their names."
        }
        // Polars refuses a placeholder with no expression, an expression with no placeholder and an
        // unmatched brace when it builds the call, whether the table has rows or not. It also reads
        // placeholders such as {0}, {name} and {:.2f}, which are not offered.
        Rule::FormatPlacesAreTheArguments => {
            "`f_string` of `pl.format` must hold only `{}` placeholders, one per expression in `args`, and write a literal brace as `{{` or `}}`. Correct the placeholders, or add or remove an expression."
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
        // Polars refuses an unknown time zone. It refuses `*`, which stands for any time zone in a
        // dtype, where format holds no offset: at schema resolution where format is given, and at
        // execution where Polars infers it, except where strict=False gives only nulls or the table
        // has no rows, which the rule refuses as well, since a naive result gives a later step
        // nothing to read.
        //
        // Polars resolves `*` as the time zone of a `Datetime` in every call that takes a time
        // zone. At execution it refuses `*` in `dt.replace_time_zone`, `polars.datetime` and
        // `polars.datetime_range`, in the in-memory and the streaming engine. An empty table is
        // refused too, except where `polars.datetime` reads columns. It takes `*` in
        // `dt.convert_time_zone`, in a cast to a `Datetime` with the time zone `*` and in
        // `str.to_datetime` with an offset directive in `format`. For `*`, this rule reads
        // `str.to_datetime` only.
        Rule::TimeZoneIsValid => {
            "`time_zone` must be an IANA time zone such as `Europe/London` or a whole-hour offset such as `+01:00`; `*` in `str.to_datetime` needs an offset directive such as `%z` in `format`. Correct it, or add `%z`."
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
        // wide or a string that is no date, is for the value to decide. Python takes a string for
        // Duration as a null, silently, which the rule refuses, stricter than Python there.
        Rule::TypedListElementsFitTheirDtype => {
            "The elements of a list literal with a `List` dtype must fit its inner dtype, and for `Date`, `Datetime` or `Time` be all strings or hold no string. Correct the elements, or set another inner dtype."
        }
        // Python's Series constructor types the list by its first element that is not null, accepts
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
        // the fields and the values. A Struct given as a bound of clip, Polars refuses or panics
        // on. It applies an operator field by field beside a Struct, and beside another operand
        // irregularly, which the rule leaves to the tables.
        //
        // A null beside a Struct is cast to the Struct, and the operator is applied to each field
        // beside a null of the field's dtype, at every depth of Structs (`coerced_binop_dtype`,
        // `_struct_arithmetic`), where the schema says the dtypes of the Struct
        // (`get_arithmetic_field`). So the rows hold a Duration for - of two Dates, Datetimes or
        // Times, UInt32 for + of two Booleans and for arithmetic of Arrays or Lists of them, and a
        // Decimal of precision 38 for one of a lower precision; Polars panics on Arrays of Null
        // (#861). `/` gives Float64 for a Struct of numeric fields on a table with no rows, and
        // refuses it on rows.
        Rule::StructArithmeticNeedsNumbers => {
            "`abs`, `neg`, `sign`, `clip` and `pow` take no `Struct`, and `+`, `-`, `*`, `/`, `//`, `%` and `truncdiv` take no `List` after a `Struct`, nor a numeric or `Boolean` operand beside a `Struct` with a `String`, `Binary`, `Date`, `Datetime` or `Time` field. Beside a null, at any depth of `Struct`s, `-` takes no `Date`, `Datetime` or `Time` field and `+` no `Boolean` field; `+`, `-`, `*`, `//`, `%` and `truncdiv` take no `Decimal` field of a precision below 38, `List` of `Boolean` or `Array` of `Boolean` or `Null`; and `/` takes no `Struct` of numeric fields only. Apply the operation to a field with `struct.field`."
        }
        // Polars refuses min, max, mean, zero and one where the Struct holds a null, as the missing
        // cells of a pivot do, and leaves the Struct as it is where it holds no null.
        Rule::StructIsFilledForwardOrBackward => {
            "`strategy` of `fill_null` on a `Struct` must be `forward` or `backward`. Set `strategy` to one of them, or give a `value`."
        }
        // An expression whose length depends on the data, such as `head` or `unique`, matches
        // neither the table's length nor another length it is not known to equal. Polars' in-memory
        // engine broadcasts a scalar to `new` and `default`, not they to it, and refuses them as
        // of another length; its streaming engine, which a step runs on, takes a `default` as long
        // as the table beside a scalar, which the rule refuses in both.
        Rule::ValuesMeetInCount => {
            "Operands must be scalars or as long as one another, and `new` and `default` of `replace` and `replace_strict` a scalar where the expression is one. Use an aggregation such as `first`."
        }
        // Python reads a sequence of seven bool and refuses another length, or a None among them,
        // before Polars is asked.
        Rule::WeekMaskIsSevenFlags => {
            "`week_mask` must be seven Booleans, Monday first, with no null. Give one Boolean for each day of the week."
        }
        // Polars refuses a mask of seven False at execution, not at schema resolution, whether the
        // table has rows or not, in the in-memory and the streaming engine.
        Rule::WeekMaskHasABusinessDay => {
            "`week_mask` must hold at least one `True`. Set at least one day to `True`."
        }
        // A scalar that a method took of a scalar is not as long as the group either. A rank of
        // the group's rows by such a value is refused whatever `mapping_strategy` is, as the
        // ranking needs a key as long as the group.
        Rule::WindowInputIsNotCounted => {
            "The expression before `over` must be as long as its group. Use an elementwise expression, or set `mapping_strategy` to `join` or `explode`."
        }
        // Polars refuses the length of the window's output. Only `year` to `microsecond` of
        // `dt.replace` widen a scalar so; in a window, another method of a scalar given a column
        // broadcasts the scalar to each row.
        Rule::WindowInputIsNotWidened => {
            "The expression before `over` must not apply `dt.replace` to a scalar with any of `year` to `microsecond` as long as the table. Give each of these parameters a scalar, or apply `dt.replace` to a column."
        }
        // Polars panics on a pattern there as it builds `rolling` or `group_by_dynamic`, and
        // refuses a name the table lacks. `Expr.rolling` in a `select` refuses such a name too,
        // and takes some patterns, such as one that matches one column. The entry holds its
        // index to one name in every context, so the rule refuses a pattern.
        Rule::WindowIndexIsAColumn => {
            "`index_column` must be the name of one column of the table, not a pattern. Pick a column, or add it with `with_columns` first."
        }
        // Polars refuses another dtype, such as a `String`, at execution: for `rolling` and
        // `group_by_dynamic` with rows and with none, and for `Expr.rolling` in a `select`.
        // `Expr.rolling` can take one on a table of no rows, such as in `over`. The entry holds
        // its index to one list of dtypes in every context.
        Rule::WindowIndexIsADateOrInteger => {
            "`index_column` must be a `Date`, `Datetime`, `Int32` or `Int64` column, or for `rolling` also `UInt32` or `UInt64`. Cast it, or pick another column."
        }
        // Polars adds the days of the weekday to the start as nanoseconds, which an integer index
        // counts as that many integers.
        Rule::WeekdayStartNeedsADate => {
            "A weekday `start_by` needs a `Date` or `Datetime` `index_column`. Use `window` or `datapoint` beside an integer index."
        }
        // Polars does not broadcast these keys: wrong rows, `ShapeError` or a panic.
        Rule::WindowKeyGivesEachRowAValue => {
            "Each `group_by` key beside `index_column` must give one value per row. Use a column, or an elementwise expression of columns."
        }
        // Polars finds no supertype of two time zones at schema resolution, and fails where `shift`
        // is filled with a value of another time zone. The bounds of a range may not be naive
        // beside time-zone-aware either.
        Rule::MomentsShareAZone => {
            "The `Datetime` operands of one operation, such as a comparison, difference, fill, `when`, list elements or range bounds, must have one time zone. Convert them with `dt.convert_time_zone` or `dt.replace_time_zone`."
        }
        // Polars takes the parameter as a scalar, and cannot tell before execution that a value a
        // method such as `head` selects is one; an aggregation it can tell is one.
        Rule::ParameterTakesOneValue => {
            "The parameter must be a scalar, and the result of a method such as `head`, `filter` or `unique` is not a scalar. Write a literal, or an aggregation such as `sum` or `first`."
        }
        // Polars finds no file at an empty path.
        Rule::PathIsNotEmpty => "A path must not be empty. Write the path of a file.",
        // Polars reads `file:`, and a name before `://`, as a URL of a file or a cloud location,
        // which a step document does not hold. The rule also refuses a relative `name:rest`,
        // which Polars reads as a local file.
        Rule::PathIsNotAUrl => {
            "A path must name a local file, with no scheme such as `s3:` or `file:`. Write the path of a file."
        }
        // Polars reads a first part `~` as the home folder of the user, so the file would depend
        // on the machine. The rule also refuses a name that begins with `~`, which Polars reads
        // as a file of that name.
        Rule::PathDoesNotBeginWithATilde => {
            "A path must not begin with `~`, which can name a home folder of one machine. Write an absolute path, or a path inside the workspace."
        }
        // The operating system reads `..` after a link from the folder that the link names, so
        // that the text of a path does not say which file it names.
        Rule::PathHasNoParentPart => {
            "A path must have no `..` part. Write the path of the file without it."
        }
        // A relative path is written one way, so that two documents that name one file of a
        // workspace write it alike.
        Rule::RelativePathHasPlainParts => {
            "A relative path must be names joined by `/`, with no `.` part and no empty part. Write the folder names and the file name, with one `/` between them."
        }
        // Python takes each count of a reader, such as `n_rows` and `skip_rows`, as an unsigned
        // integer, and raises for a negative one when the scan is built.
        Rule::RowCountIsUnsigned => {
            "A count of rows or of lines must not be negative, because Python takes it as an unsigned integer. Write `0` or a larger integer, or remove the argument."
        }
        // Python takes the offset of a named row index as an unsigned integer of the row index,
        // and raises for one out of its range when the scan is built.
        Rule::RowIndexOffsetFitsTheIndex => {
            "`row_index_offset` beside `row_index_name` must be `0 <= n <= 2^32 - 1`, the range of the row index, a `UInt32`. Write an integer in that range."
        }
        // A Python `dict` holds a key once, so Python cannot pass a column twice.
        Rule::SchemaColumnsAreNamedOnce => {
            "A `dict` of columns and dtypes of a reader must name each column once, as a Python `dict` holds a key once. Remove one of the two entries of the column."
        }
        // Polars inserts the row index into the schema of the scan by its name, without a check:
        // the column of `schema` becomes the row index, with no error where Polars finds no column
        // of the file left over, such as with `extra_columns` at `ignore`, of a Parquet file on a
        // file with no row or with a key that the file lacks, and of a file of JSON lines, whose
        // keys beside `schema` it drops.
        Rule::RowIndexNameIsNoSchemaColumn => {
            "`row_index_name` must not be a column of `schema`, because Polars puts the row index in the place of that column. Give the row index a name that `schema` does not have."
        }
        // Polars inserts the row index into the schema of the scan by its name, without a check,
        // and the schema of `scan_lines` holds the column of the lines alone, so the row index
        // takes its place, on a file with rows and on an empty one.
        Rule::RowIndexNameIsNoLineColumn => {
            "`row_index_name` must differ from `name`, its default `line` included, because Polars puts the row index in the place of the column of the lines and gives no error. Give the row index or the column of the lines another name."
        }
        // Polars' CSV reader holds the separator, the quote and the end of a line as one byte
        // each. Python refuses a longer `separator` or `quote_char` when the scan is built, and
        // gives Polars the first byte of a longer `eol_char`, with no error.
        Rule::CsvByteIsOneByte => {
            "`separator` and `eol_char` must be one byte each, and `quote_char` one byte or empty, because Polars splits a CSV file at single bytes. Write one ASCII character."
        }
        // Polars does not check a byte that is both the quote and the separator, or the quote and
        // the end of a line: it loses rows with no error, or refuses them. It reads a separator
        // that is the end of a line as one column.
        Rule::QuoteCharDiffers => {
            "`quote_char` must differ from `separator` and from `eol_char`, their defaults included, because one byte cannot both quote a field and end a field or a line. Change one of them, or write an empty `quote_char` to turn quoting off."
        }
        // Polars reads each line that begins with the prefix as a comment, and each line begins
        // with the empty string.
        Rule::CommentPrefixIsNotEmpty => {
            "`comment_prefix` must not be empty, because each line begins with the empty string and would be a comment. Write the characters that begin a comment line, or remove `comment_prefix`."
        }
        // Polars' CSV reader reserves memory for the rows that it infers the dtypes from before it
        // reads one, and ends the process where it cannot, or panics of a capacity past
        // `isize::MAX` bytes. The reader of JSON lines reads them one at a time and reserves none.
        Rule::InferSchemaLengthIsBounded => {
            "`infer_schema_length` of `scan_csv` must be at most `1_000_000`, because Polars reserves memory for that many rows before it reads the file. Write a smaller integer, or `None` to read every row."
        }
        // Python takes the level as an `i32`, casts a level of `gzip` to a `u8` and a level of
        // `brotli` to a `u32`, and Polars refuses a level outside the range of the codec.
        Rule::CompressionLevelFitsTheCompression => {
            "`compression_level` must be `0..=9` for `gzip`, `0..=11` for `brotli` and `1..=22` for `zstd`, and an `Int32` for a `compression` that takes no level, because Python refuses another level or writes a different one. Write a level in that range, or remove `compression_level`."
        }
        // Polars' Parquet and IPC writers convert their size to the row index and panic where it
        // does not fit, and Python refuses a negative integer.
        Rule::SizeInRowsFitsTheIndex => {
            "`row_group_size` and `record_batch_size` must be `0 <= n <= 2^32 - 1`, because Polars counts the rows of a row group and of a record batch in a `UInt32`. Write an integer in that range, or remove the argument."
        }
        // Python takes `data_page_size` as an unsigned integer.
        Rule::DataPageSizeIsUnsigned => {
            "`data_page_size` must not be negative, because Python takes it as an unsigned integer. Write `0` or a larger integer, or remove `data_page_size`."
        }
        // A Python `dict` holds a key once, so Python cannot pass a key twice.
        Rule::MetadataKeysAreNamedOnce => {
            "`metadata` must name each key once, as a Python `dict` holds a key once. Remove one of the two entries of the key."
        }
        // Polars' reader takes the Arrow schema of a file from this key.
        Rule::MetadataKeepsArrowSchema => {
            "`metadata` must hold no key `ARROW:schema`, because Polars reads the schema of the file from that key, and a value there can give a file that Polars cannot read. Write the entry under another key."
        }
        // Parquet has no group without a field.
        Rule::ParquetStructHasAField => {
            "A table written to Parquet must hold no `Struct` with no field, at any depth, because Parquet has no group without a field. Remove the column, or give the `Struct` a field."
        }
        // Polars' writer of JSON has no case for `Binary` and panics on it at execution, where
        // the table has a row, and writes an empty file of a table with no rows. The rule reads
        // the planned dtype.
        Rule::JsonLinesHoldNoBinary => {
            "A table written by `sink_ndjson` must not hold `Binary`, `Map` or extension dtypes, at any depth, because Polars panics where it writes a `Binary` to JSON, and a `Map` or an extension dtype can hold one. Cast the column to another dtype, or remove it."
        }
        // Polars writes a numeric value, a Boolean and a temporal value without a quote under the
        // default `quote_style`, and a line end after each row.
        Rule::CsvByteStandsApartFromValues => {
            "`separator` and `quote_char` of a CSV writer must not be a line end, an ASCII letter or digit, `+`, `-` or `.`, and `quote_char` beside `decimal_comma` must also differ from `,`, because Polars writes these characters unquoted in numeric values, dates and line ends. Write another character, such as `;`, `|` or a tab."
        }
        // Polars refuses a `List` and a `Struct` when it makes its serializer, and each other such
        // dtype when it serializes a value of one.
        Rule::CsvColumnDtypeIsWritten => {
            "A table written to a CSV file must not hold a `List`, `Array`, `Struct`, `Duration`, `Binary`, `Map` or extension column, because Polars fails to write a value of these dtypes to a CSV file. Cast the column to a dtype that CSV holds, or remove it."
        }
        // Python takes the level as a `UInt32`, and Polars' `gzip` panics on most levels past 9.
        Rule::ExternalCompressionLevelFitsTheCompression => {
            "`compression_level` of `sink_csv` and `sink_ndjson` must be `0..=9` for `gzip` and a `UInt32` for `zstd` and `uncompressed`, because Python takes it as a `UInt32` and the levels of `gzip` are `0..=9`. Write a level in that range, or remove `compression_level`."
        }
        // Python's wrapper takes a string of one byte for each.
        Rule::CsvWriterByteIsOneByte => {
            "`separator` and `quote_char` of a CSV writer must be one byte each, because Python refuses a string of another number of bytes. Write one ASCII character."
        }
        // Polars refuses another body at schema resolution, in the in-memory and the streaming
        // engine, on a table with rows and on an empty one.
        Rule::CumulativeEvalBodyIsScalar => {
            "The body of `cumulative_eval` must give a scalar for each prefix, as `element().sum()` does. End it with an aggregation, such as `sum` or `last`."
        }
        // Polars refuses such a body in a group or a window at execution, in the in-memory engine,
        // and in the streaming engine where the table has rows.
        Rule::CumulativeEvalBodyReadsNoColumnInAGroup => {
            "In `agg`, `having`, `over`, `rolling`, the time groupings, `pivot` or another body, the body of `cumulative_eval` must read no column, as Polars reads no column per prefix there. Read the elements alone, or use `cumulative_eval` in a `select`."
        }
        // Polars plans the dtype of the body and computes a `List` for each group there, in the
        // in-memory engine, or in the streaming engine the values of the earlier groups, with no
        // error, and a call after it can read past the end of a buffer. On a table with no rows it
        // computes nothing, which the rule refuses too.
        Rule::FieldStandsInAStructBody => {
            "`pl.field()` stands only in an item of `struct.eval` or `struct.with_fields`, whose `Struct` it reads a field of. Read a field elsewhere with `struct.field`."
        }
        Rule::FieldStandsInNoElementBody => {
            "`pl.field()` is not read in a body over elements inside a struct body: Polars gives it the fields of other rows there, or refuses it. Read the field in an item outside that body."
        }
        Rule::StructBodyMeetsTheRows => {
            "Where the `Struct` may not have one value for each row, no item of `struct.eval` or `struct.with_fields` reads the rows of the table, as a column, `element()`, `len()`, `row_index()`, `arg_sort_by` or a window does: Polars' engines can refuse it or give values that differ. Add the value to the `Struct` first."
        }
        Rule::StructBodyFollowsNoFieldOfOneValueInAGroup => {
            "In a group or a window, `struct.eval` and `struct.with_fields` follow no field of a `Struct` that has one value for each group, and no value made of one that Polars does not plan as a scalar: Polars can panic. Apply them before the `Struct` has one value for each group."
        }
        Rule::StructOfOneValueTakesOperatorsInAGroup => {
            "In a group or a window, each item of `struct.eval` or `struct.with_fields` after a `Struct` of one value for each group is made of fields, literals and aggregations, with arithmetic but `**`, comparisons, logic, casts, output names and null tests alone: on another call Polars can panic or give wrong values. Apply the call before the `Struct` has one value for each group."
        }
        Rule::StructBodyKeepsItsDtypeOverNoGroup => {
            "In `agg`, `having`, `pivot`, `rolling`, the time groupings and `Expr.rolling`, and in an `over` inside one of them or inside a body of a list or an array, a `Struct` that is no literal and no aggregation followed by operators alone (arithmetic but `**`, comparisons, logic, casts, output names (`name.keep` apart) and null tests) takes no item of one value for each group, and there, in `rolling`, the time groupings and `Expr.rolling`, such a `Struct` and its items take only columns, fields, `element()`, literals, connected values, `polars.struct`, `struct.field`, struct bodies and those operators: otherwise Polars can give `Null` values in place of the `Struct` over no group. Compute it in a step before."
        }
        Rule::LiteralStructInAGroupTakesLiterals => {
            "After a literal `Struct` in a group or a window, each item of `struct.eval` or `struct.with_fields` is made of fields, literals and connected values, with arithmetic, comparisons, logic, casts, output names and null tests alone: Polars can panic on another item, or its engines differ. Compute it in a step before."
        }
        Rule::CumulativeEvalFollowsNoScalarInAGroup => {
            "In `agg`, `having`, `over`, `rolling`, the time groupings, `pivot` or another body, `cumulative_eval` must not follow a scalar, such as an aggregation, `len()`, a literal, a connected value or a field of a `Struct` of one value, as Polars does not give the result that it plans for one there. Apply it to a column, or use it in a `select`."
        }
        // Where no prefix holds `min_samples` values, Polars runs the body on none, and a call that
        // runs once for each prefix, or an aggregation such as `product`, gives `Null` values in
        // place of the planned dtype. A later call on them, and a group of which no prefix holds
        // the values, can panic.
        Rule::CumulativeEvalBodyKeepsItsDtype => {
            "The body of `cumulative_eval` takes only calls that keep their dtype where Polars runs it on no prefix. It takes no call such as `cum_sum`, `rank` or `product`, no `bin_intervals` given a count, no `fill_null` with `min`, `max` or `mean`, and no condition or `fill_nan` whose parts are of two kinds or of a kind that cannot be told. With one, Polars can give `Null` values in place of the planned dtype where too few values are not `null`, and can panic there or in a later call. Remove that call, give the condition parts of one kind, or set `min_samples=0` in a `select`."
        }
        // Polars evaluates the keys of a window in such a body on a frame of no columns and refuses
        // the column at execution, in the in-memory and the streaming engine. On a table with no
        // rows it evaluates no body, which the rule refuses too.
        Rule::CumulativeEvalWindowReadsNoColumn => {
            "In the body of `cumulative_eval`, `over` must not partition by a column, as Polars reads no column per prefix there. Partition by `element()`, or remove `over`."
        }
        // Python takes `min_samples` as an unsigned integer and refuses a negative one before
        // Polars is asked.
        Rule::CumulativeEvalMinSamplesIsUnsigned => {
            "`min_samples` of `cumulative_eval` must be `>= 0`. Set it to such an integer, or remove it."
        }
        // Polars does not check the two bytes against each other.
        Rule::CsvWriterQuoteCharDiffers => {
            "`quote_char` and `separator` of a CSV writer must be two different bytes, their defaults included, because one byte cannot both quote a field and end it. Change one of them."
        }
        // Polars refuses the rows of a table with no column, and writes a line end alone of one
        // with no rows.
        Rule::CsvTableHasAColumn => {
            "A table written to a CSV file must have a column, because Polars cannot read back a CSV file of a table of zero columns. Keep a column in the table, or remove the writer."
        }
        // Polars checks the ending of a path that it opens, and not of an opened file.
        Rule::ExtensionFitsTheCompression => {
            "With `check_extension` at `True`, the ending of `path` must be `.gz` or none for `gzip`, `.zst` or none for `zstd`, and another than `.gz`, `.zst` and `.zstd` for `uncompressed`, because Polars refuses another ending of a path. Change the ending, or set `check_extension` to `False`."
        }
        // Rust formats a float with at most `u16::MAX` decimals and panics on more.
        Rule::FloatPrecisionFits => {
            "`float_precision` must be `0 <= n <= 65535`, because Python takes it as an unsigned integer and Polars formats a float with at most 65535 decimals. Write an integer in that range, or remove `float_precision`."
        }
        // Polars writes the terminator after the header and each row as it is.
        Rule::LineTerminatorEndsARow => {
            "`line_terminator` must not be empty, hold the `separator` or the `quote_char`, their defaults included, or consist of ASCII letters, digits, `+`, `-`, `.` and the `,` of `decimal_comma` alone, because Polars writes it as it is after each row, and a reader then cannot always tell the end of a row from a separator, a quote or a value. Write a line end such as `\\n` or `\\r\\n`."
        }
        // Polars writes the `null_value` as it is given in the place of a null, inside quotes
        // under `"always"` alone.
        Rule::NullValueNeedsNoQuotes => {
            "`null_value` must not hold the `quote_char`, nor, unless `quote_style` is `\"always\"`, the `separator` or a line end, because Polars writes it as it is given. Write a `null_value` of other characters, or set `quote_style` to `\"always\"` for a separator or a line end."
        }
        // Polars' writer of a float in scientific notation with a comma keeps the text of each
        // float in a buffer that it does not clear.
        Rule::ScientificDecimalCommaNeedsAPrecision => {
            "`float_precision` must be set where `float_scientific` and `decimal_comma` are both `True`, because Polars then writes each float after the text of the floats before it. Set `float_precision`, or remove `float_scientific`."
        }
        // Polars writes a temporal value with no escape, inside quotes under `"always"` and
        // `"non_numeric"` alone.
        Rule::TemporalFormatNeedsNoQuotes => {
            "`date_format`, `time_format` and `datetime_format` must not write the `quote_char`, nor, under a `quote_style` of `\"necessary\"`, its default, or `\"never\"`, the `separator` or a line end, because Polars writes a temporal value as the format gives it there. Write the format without these characters, or set `quote_style` to `\"always\"`."
        }
        // Python raises when the scan is built for `0`, beside `schema` too, and for a negative
        // integer. Polars' native reader of JSON lines reads each line of the file for `0`.
        Rule::InferSchemaLengthIsPositive => {
            "`infer_schema_length` of `scan_ndjson` must be `n >= 1` or `None`, because Python refuses a smaller integer, beside `schema` too. Write a positive integer, or `None` to read every line."
        }
        // Polars keeps one column for a name of `new_columns`, and reads the lines of the file
        // by the columns that are left.
        Rule::NewColumnsAreNamedOnce => {
            "`new_columns` must name each column once, because Polars keeps one column for a name. Give each column a name of its own."
        }
        // Without a header Polars takes the names of `schema`, and does not read those of
        // `new_columns`: it checks only their number, at execution, and only on a file with a row.
        Rule::NewColumnsBesideSchemaNeedAHeader => {
            "`new_columns` must hold no name beside `schema` where `has_header` is `False`, because Polars then names the columns by `schema` alone. Write the names in `schema`, or remove `new_columns`."
        }
        // Polars reads the dtypes of `schema` and skips `schema_overrides` beside it.
        Rule::SchemaOverridesStandWithoutSchema => {
            "`schema_overrides` must not stand beside `schema`, because Polars does not read the overrides there and gives no error. Write each dtype in `schema`, or remove `schema`."
        }
        // Python raises for the two when the scan is built.
        Rule::IgnoredExtraColumnsAreTruncated => {
            "`truncate_ragged_lines` must not be `False` beside `extra_columns` at `ignore`, because Python refuses the two together: a line with a column to ignore is a line with more fields. Remove `truncate_ragged_lines`, or write `True`."
        }
        // Polars' CSV reader has no parser of these dtypes, and refuses the rows of a file that
        // has one. No cast from a `String` or an integer gives a `List`, a cast from a `String`
        // gives a `Duration` only of an integer in text, and a strict cast to `Null` refuses each
        // value. The reader of JSON lines has no parser of a `Time` or a `Duration`: it refuses
        // the rows of a file that has a value of one, and in a `List` beside `ignore_errors` it
        // gives a string as null and casts a number.
        Rule::ReaderReadsTheDtype => {
            "The dtype of a column must be one that Polars reads from the file of the reader, because the reader has no parser of the file's text for another dtype. Write `Int64` for a `Duration` and `cast` it, `String` for a `Time` and use `str.to_time`, `String` for a `List` of `Time` and use `str.json_decode`, `String` for a `Binary` of `scan_csv` and `cast` it, and for a `List` or `Null` of `scan_csv` write `String` and use `str.split`, `str.json_decode` or `cast` with `strict=False`."
        }
        // A session without a workspace has no folder that a relative path is inside.
        Rule::RelativePathNeedsAWorkspace => {
            "A relative path is inside the workspace folder, and this session has none. Write an absolute path."
        }
        // Polars compiles the pattern before it reads a row and refuses one it cannot compile,
        // whether the table has rows or not.
        Rule::PatternIsValid => {
            "A pattern must be a valid regular expression, such as `[0-9]+`. Correct it."
        }
        // Polars builds the value with chrono and unwraps a result that Int64 nanoseconds
        // cannot hold, so it panics at execution on a value out of those bounds, in every build;
        // components that are not integer or float literals without an explicit dtype may make one,
        // which the rule cannot read. Int64 nanoseconds hold values from
        // 1677-09-21 00:12:43.145224192 to 2262-04-11 23:47:16.854775807, which the clause names.
        Rule::NanosecondMomentIsHeld => {
            "With `time_unit=\"ns\"`, the parts of `pl.datetime` must be integer or float literals without an explicit dtype, and the values of it and `pl.datetime_range` must be in bounds for `ns`. Set `time_unit` to `us` or `ms`."
        }
        // Polars parses such a format with its own parser, which begins at 1 January of the year 1
        // and sets the year only for %Y and %y. Int64 nanoseconds cannot hold the year 1: a build
        // with overflow checks panics at execution and a release build wraps the value, in the in-
        // memory and the streaming engine. A format Polars hands to chrono, as one with %.f or %j,
        // and exact=False, need no such year.
        Rule::NanosecondMomentHasAYear => {
            "A `format` for a `Datetime` in `ns` with `exact=True` must not use only directives among `%d %m %b %B %H %M %S %R %T %X %3f %6f %9f`, with no `%Y` or `%y`. Add `%Y`, or set `time_unit` to `us` or `ms`."
        }
        // Polars writes the zeros through a 16-bit formatting width and panics where the padding,
        // the length less that of the string, exceeds it, in every build. The rule holds the
        // length, which it can read, and not the padding, which the rows decide, so it refuses some
        // lengths Polars could write; a length the rows decide is held to the same bound when the
        // call is built.
        Rule::BinArgumentIsValid => {
            "`intervals` takes an integer count or a list of breakpoints, `quantiles` a count, a float or a list of fractions, and `ranks` a count or a list of fractions, with `0 <= q <= 1` and non-decreasing. Correct the argument."
        }
        Rule::BinBreaksAreValid => {
            "A list of breakpoints must hold no null, be non-decreasing and hold values of one dtype that cast to the dtype of the column, or to the supertype of both where both are numeric. Correct `intervals`."
        }
        Rule::BinCountIsWithinBounds => {
            "A count of bins must be `1 <= n <= 100000`, since Polars refuses zero bins and allocates the breakpoints of a count before it reads the column. Set the count within these bounds."
        }
        Rule::BinCountTakesNumeric => {
            "A count of bins in `bin_intervals` takes a numeric column only. Cast the column to a numeric dtype, or give `intervals` a list of breakpoints."
        }
        Rule::BinLabelsAreOneForEachBin => {
            "`labels` must be `False` or a list of strings that differ, one for each bin: one more than the breakpoints or fractions, or as many as the count. Correct `labels`."
        }
        Rule::CatMethodTakesCategories => {
            "`cat.len_bytes`, `len_chars`, `starts_with`, `ends_with` and `slice` take a `Categorical` or an `Enum` only, and Polars panics on another dtype. Cast the column, or use the method of the `str` namespace."
        }
        Rule::CatToTakesCategories => {
            "`cat.to` casts to a `Categorical` or an `Enum` only. Set `dtype` to one of them, or use `cast`."
        }
        Rule::CatToTakesCodes => {
            "`cat.to` takes codes, which a `String` and a `Struct` do not hold. Cast a `String` of categories with `cast`, or read a field of a `Struct` with `struct.field` first."
        }
        Rule::ZfillWidthFits => "`length` of `str.zfill` must be `<= 65535`. Decrease `length`.",
        // Polars refuses a zero step, an interval <= 0, bounds the dtype does not hold, a negative
        // n of head, tail and limit, a negative length to slice a value or the bytes of one by, a
        // float n, offset or length of them, gather_every with n=0, and a LazyFrame.slice
        // whose offset + length exceeds 2^63 - 1, the last row index it counts. It casts
        // the n of extend_constant to UInt64: an integer 0 <= n <= 2^64 - 1, a float -1 < n
        // < 2^64, which it truncates, or a string of such an integer, and no null; it
        // refuses another in the in-memory engine and panics on it in the streaming engine,
        // whatever the values. It casts the by of repeat_by strictly to UInt32 and refuses
        // a value that does not cast, whatever the rows; a null gives a null list. It takes
        // the bin_count of hist as an unsigned integer and makes that many bins, so that a
        // negative one and one past what a column holds make no histogram.
        Rule::RangeIsValid => {
            "Ranges need a non-zero `step`, `interval > 0` and bounds the dtype holds; `repeat`, `Expr.head`, `Expr.tail` and `Expr.limit` need integer `n >= 0`; `Expr.slice` an integer `offset` and integer `length >= 0`; `bin.slice` and `cat.slice` `length >= 0`; `LazyFrame.slice` `offset + length <= 2^63 - 1`; `gather_every` a non-zero `n`; `extend_constant` `n` castable to `UInt64`; `repeat_by` `by` castable to `UInt32`; `hist` `0 <= bin_count <= 4294967295`. Correct the argument."
        }
        // Polars refuses the rows of a replacement given another length at execution.
        Rule::ReplacementValuesMatchInNumber => {
            "`new` of `replace` and `replace_strict` must be a scalar or as long as `old`, and `default` a scalar or as long as the expression. Give a scalar, or as many values as `old` for `new` and as the expression for `default`."
        }
        // Polars refuses it for `rolling_sum`, `rolling_min`, `rolling_max`, `rolling_mean`,
        // `rolling_median`, `rolling_std`, `rolling_var`, `rolling_quantile` (whose `window_size`
        // is 2 where it is not set) and `rolling_rank`, and `rolling_corr` and `rolling_cov`, in
        // the in-memory engine, and in the streaming engine where the expression holds values;
        // where it holds none its streaming engine gives an empty result. `rolling_skew` and
        // `rolling_kurtosis` give null for it and are not refused.
        Rule::RollingMinSamplesFitsTheWindow => {
            "`min_samples` of `rolling_sum`, `rolling_min`, `rolling_max`, `rolling_mean`, `rolling_median`, `rolling_std`, `rolling_var`, `rolling_quantile`, `rolling_rank`, `rolling_corr` and `rolling_cov` must be `<= window_size`. Decrease `min_samples`, or increase `window_size`."
        }
        // Polars casts the `Struct` to a numeric dtype field by field and panics at execution,
        // whatever the window, the key and the fields, in the in-memory and the streaming
        // engine.
        Rule::RollingValuesAreNotAStruct => {
            "`rolling_mean`, `rolling_median`, `rolling_quantile`, `rolling_std` and `rolling_var`, and their `_by` forms, do not take a `Struct`. Apply it to a field, as `struct.field(\"<name>\")` does, or to another column."
        }
        // Where the expression holds values, Polars refuses a key of one value beside many, of many
        // beside one, and of zero values beside any as of another length, in the in-memory and the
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
/// Python's own error and not dageist's words. The list is kept by rule: a rule whose sites append
/// clauses of both kinds, Polars' error at one site and dageist's words at another, such as
/// `range-is-valid`, `typed-list-elements-fit-their-dtype`, `struct-arithmetic-needs-numbers` and
/// the three rules of `update`, stays out of it, so that its clauses are drawn as dageist's words.
const CLAUSES_QUOTING_POLARS: &[Rule] = &[
    Rule::KeyFlagsAreOneForEachKey,
    Rule::RollingMinSamplesFitsTheWindow,
    Rule::EwmDecayIsValid,
    Rule::ColumnPlaceIsInTheTable,
    Rule::FieldIndexIsInTheStruct,
    Rule::OneOrZeroFitsTheDtype,
    Rule::TypedListIsGivenAListDtype,
    Rule::TypedListMeetsOneDtype,
    Rule::ReinterpretTakesSignedOrADtype,
    Rule::StrptimeDtypeIsATime,
    Rule::TimeFormatIsReadable,
    Rule::WeekMaskHasABusinessDay,
    Rule::WeekMaskIsSevenFlags,
    Rule::JsonPathIsValid,
    Rule::PatternIsValid,
    Rule::OverlappingIsNotLeftmost,
    Rule::ReplacementListsHoldNoNull,
    Rule::GatherIndicesAreWholeNumbers,
    Rule::ExplodeTakesAColumn,
    Rule::ExplodeTakesListsAndArrays,
    Rule::UnnestTakesStructs,
    Rule::UnnestFieldsMeetNoColumn,
    Rule::UnpivotValuesShareADtype,
    Rule::UnpivotNamesMeetNoColumn,
    Rule::FillNullTakesAValueOrAStrategy,
    Rule::FillNullLimitNeedsADirection,
    Rule::FirstSortedColumnIsInTheTable,
    Rule::UniqueKeysAreNotEmpty,
    Rule::UniqueKeyIsNotABareValue,
    Rule::SampleTakesNOrAFraction,
    Rule::HistBinsIncrease,
    Rule::HistTakesBinsOrABinCount,
];

/// Whether the clause of a refusal by `rule`, the words that follow its statement, is Polars' or
/// Python's own error, quoted, and not dageist's own words of the case.
#[must_use]
pub fn clause_quotes_polars(rule: Rule) -> bool {
    CLAUSES_QUOTING_POLARS.contains(&rule)
}

/// Whether the rule governs the entry `entry` standing in `context`, as the
/// root function of an expression or a method that follows it: it is the entry the rule is
/// about, or the entry is the last method of an expression in the context the rule is about.
#[must_use]
pub fn rule_governs(rule: Rule, entry: &str, context: Context) -> bool {
    match rule {
        Rule::ElementOnlyInABody => entry == "polars.element",
        Rule::FieldStandsInAStructBody => entry == "polars.field",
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
        | Rule::ConcatCastsToTheSupertype
        | Rule::ConcatDecimalsAreOneDtype
        | Rule::ConcatTakesNoStrict
        | Rule::AlignSharedColumnsAreKeys
        | Rule::AlignTakesACommonColumn
        | Rule::DateDiffTakesDatesOrTimes
        | Rule::ArrayWidthIsALiteral
        | Rule::TimeRangeBoundIsNoStruct
        | Rule::FormatPlacesAreTheArguments
        | Rule::FlatNumberIsNoList
        | Rule::NameKeepNeedsAColumn
        | Rule::ColumnPlaceIsInTheTable
        | Rule::OneOrZeroFitsTheDtype
        | Rule::PivotAggregateReadsNoColumn
        | Rule::BodyGivesOneColumn
        | Rule::ArrayEvalBodyIsLengthPreserving
        | Rule::AggregatedBodyIsNoConstant
        | Rule::ListFilterPredicateIsBoolean
        | Rule::ColumnInABodyMeetsTheRows
        | Rule::RollingStandsInNoElementBody
        | Rule::ArgSortByNamesItsFirstKey
        | Rule::OverlappingIsNotLeftmost
        | Rule::ReplacementListMeetsThePatterns
        | Rule::ReplacementListsHoldNoNull
        | Rule::DurationIsValid
        | Rule::ElementDtypeIsImplemented
        | Rule::ElementDtypeIsMeasured
        | Rule::CastGivesTheNamedDtype
        | Rule::DtypeOfEachValueIsRead
        | Rule::NestedStructsShareFields
        | Rule::ArrayCutIsOfAConstant
        | Rule::ArrayPlaceIsInTheWidth
        | Rule::ArrayCutKeepsItsDtype
        | Rule::ArrayInterpolateKeepsItsDtype
        | Rule::PlaceIsNotAStruct
        | Rule::ArraysMeetAtOneWidth
        | Rule::MomentsShareAZone
        | Rule::NanosecondMomentIsHeld
        | Rule::NanosecondMomentHasAYear
        | Rule::SampleTakesNOrAFraction
        | Rule::SeedIsUnsigned
        | Rule::JoinWherePredicateIsElementwise
        | Rule::JoinWherePredicateIsNoSelection
        | Rule::JoinWhereTakesAPredicate
        | Rule::JsonEncodeTakesNoBinary
        | Rule::JsonPathIsValid
        | Rule::FieldIndexIsInTheStruct
        | Rule::FieldIsOfTheStruct
        | Rule::FieldNamesFitTheStruct
        | Rule::GroupKeysDependOnTheTable
        | Rule::GroupWindowReadsTheTable
        | Rule::GroupedNamesAreDistinct
        | Rule::IsInTakesAList
        | Rule::ItemTakesOneValue
        | Rule::KeptOrderNeedsKeysOfTheRows
        | Rule::KeyFlagsAreOneForEachKey
        | Rule::UniqueKeysAreNotEmpty
        | Rule::ExcludeFollowsASelection
        | Rule::ExplodeTakesAColumn
        | Rule::ExplodeTakesListsAndArrays
        | Rule::GatherIndicesAreWholeNumbers
        | Rule::UnnestTakesStructs
        | Rule::UnnestFieldsMeetNoColumn
        | Rule::UnpivotNamesMeetNoColumn
        | Rule::UnpivotValuesShareADtype
        | Rule::UpdateColumnsShareADtype
        | Rule::UpdateKeysArePaired
        | Rule::UpdateKeyNamesAreNotRepeated
        | Rule::AsofByColumnIsNotNestedAlone
        | Rule::AsofByColumnsShareADtype
        | Rule::AsofByIsNotEmpty
        | Rule::AsofByNamesArePairedOnce
        | Rule::AsofKeyIsOrdered
        | Rule::AsofKeysArePaired
        | Rule::AsofNearestNeedsADistance
        | Rule::AsofToleranceFitsTheKey
        | Rule::AsofToleranceIsADistance
        | Rule::AsofToleranceIsNotScaled
        | Rule::UniqueKeyIsNotABareValue
        | Rule::FillNullTakesAValueOrAStrategy
        | Rule::FillNullLimitNeedsADirection
        | Rule::FirstSortedColumnIsInTheTable
        | Rule::MatchedColumnCastsToItsDtype
        | Rule::SchemaColumnsAreInTheTable
        | Rule::TableColumnsAreInTheSchema
        | Rule::ShiftFillMeetsTheShiftedDtype
        | Rule::CategoriesAreTheSame
        | Rule::EnumLiteralIsACategory
        | Rule::EnumFillTakesNoStringLiteral
        | Rule::LiteralBesideValuesInAGroup
        | Rule::LookupListIsTyped
        | Rule::StructKeyIsNotFilledWithANumber
        | Rule::StructIsNoBoundOfALiteral
        | Rule::MomentIsNotShiftedInAnOpenNumber
        | Rule::BoundNeedsADtype
        | Rule::OpenNumberFloorDivisorBecomesNumeric
        | Rule::ReinterpretTakesSignedOrADtype
        | Rule::OpenNumberIsNotReinterpreted
        | Rule::OneColumnIsNeeded
        | Rule::ParameterTakesOneValue
        | Rule::PatternIsValid
        | Rule::PathIsNotEmpty
        | Rule::PathIsNotAUrl
        | Rule::PathDoesNotBeginWithATilde
        | Rule::PathHasNoParentPart
        | Rule::RelativePathHasPlainParts
        | Rule::RelativePathNeedsAWorkspace
        | Rule::CsvByteIsOneByte
        | Rule::QuoteCharDiffers
        | Rule::CommentPrefixIsNotEmpty
        | Rule::InferSchemaLengthIsBounded
        | Rule::InferSchemaLengthIsPositive
        | Rule::NewColumnsAreNamedOnce
        | Rule::NewColumnsBesideSchemaNeedAHeader
        | Rule::SchemaOverridesStandWithoutSchema
        | Rule::IgnoredExtraColumnsAreTruncated
        | Rule::ReaderReadsTheDtype
        | Rule::RowCountIsUnsigned
        | Rule::RowIndexOffsetFitsTheIndex
        | Rule::SchemaColumnsAreNamedOnce
        | Rule::RowIndexNameIsNoSchemaColumn
        | Rule::RowIndexNameIsNoLineColumn
        | Rule::CompressionLevelFitsTheCompression
        | Rule::SizeInRowsFitsTheIndex
        | Rule::DataPageSizeIsUnsigned
        | Rule::MetadataKeysAreNamedOnce
        | Rule::MetadataKeepsArrowSchema
        | Rule::ParquetStructHasAField
        | Rule::JsonLinesHoldNoBinary
        | Rule::CsvByteStandsApartFromValues
        | Rule::CsvColumnDtypeIsWritten
        | Rule::ExternalCompressionLevelFitsTheCompression
        | Rule::CsvTableHasAColumn
        | Rule::CsvWriterByteIsOneByte
        | Rule::CsvWriterQuoteCharDiffers
        | Rule::CumulativeEvalBodyIsScalar
        | Rule::CumulativeEvalBodyKeepsItsDtype
        | Rule::CumulativeEvalBodyReadsNoColumnInAGroup
        | Rule::CumulativeEvalFollowsNoScalarInAGroup
        | Rule::FieldStandsInNoElementBody
        | Rule::StructBodyFollowsNoFieldOfOneValueInAGroup
        | Rule::StructBodyKeepsItsDtypeOverNoGroup
        | Rule::StructOfOneValueTakesOperatorsInAGroup
        | Rule::StructBodyMeetsTheRows
        | Rule::LiteralStructInAGroupTakesLiterals
        | Rule::CumulativeEvalMinSamplesIsUnsigned
        | Rule::CumulativeEvalWindowReadsNoColumn
        | Rule::ExtensionFitsTheCompression
        | Rule::FloatPrecisionFits
        | Rule::LineTerminatorEndsARow
        | Rule::NullValueNeedsNoQuotes
        | Rule::ScientificDecimalCommaNeedsAPrecision
        | Rule::TemporalFormatNeedsNoQuotes
        | Rule::RangeIsValid
        | Rule::ReplacementValuesMatchInNumber
        | Rule::ReshapeDimensionsAreValid
        | Rule::DecimalScaleIsInRange
        | Rule::EwmDecayIsValid
        | Rule::KeyMatchesTheValues
        | Rule::HistBinsAreNoStringOrStruct
        | Rule::HistBinsIncrease
        | Rule::HistTakesBinsOrABinCount
        | Rule::HolidaysAreAListOfDates
        | Rule::IntegerBaseIsInRange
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
        | Rule::VerticalConcatColumnsMatch
        | Rule::WeekMaskHasABusinessDay
        | Rule::WeekMaskIsSevenFlags
        | Rule::WindowInputIsNotCounted
        | Rule::WindowInputIsNotWidened
        | Rule::WindowIndexIsAColumn
        | Rule::WindowIndexIsADateOrInteger
        | Rule::WindowKeyGivesEachRowAValue
        | Rule::WeekdayStartNeedsADate
        | Rule::WrittenNamesAreDistinct
        | Rule::BinArgumentIsValid
        | Rule::BinBreaksAreValid
        | Rule::BinCountIsWithinBounds
        | Rule::BinCountTakesNumeric
        | Rule::BinLabelsAreOneForEachBin
        | Rule::CatMethodTakesCategories
        | Rule::CatToTakesCategories
        | Rule::CatToTakesCodes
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

/// The rule that forbids `entry` as the root of an expression in `context`, or as a method that
/// follows it, if one does.
#[must_use]
pub fn forbids(entry: &str, context: Context) -> Option<Rule> {
    // A body of `list.eval` is a scope and no context: whoever stands in one does not ask this of
    // `element()`.
    if entry == "polars.element" && context.outer() != Outer::PivotAggregate {
        return Some(Rule::ElementOnlyInABody);
    }
    // An item of a struct body is a scope too: the walk asks this of no `field` that stands in one.
    if entry == "polars.field" {
        return Some(Rule::FieldStandsInAStructBody);
    }
    (is_made_with_an_alias(entry) && matches!(context.outer(), Outer::JoinLeft | Outer::JoinRight))
        .then_some(Rule::AliasIsNoJoinKey)
}

/// Whether the entry is an `alias` or a function that Polars or Python makes with one: each writes
/// the name it gives by an alias, which Polars refuses in a join's key. `arg_sort_by` gets its
/// alias from Polars' own Rust function. `polars.struct` gives one only to a
/// field given by name, which the entry does not say: [`adds_an_alias`](crate::call::adds_an_alias)
/// does.
pub(crate) fn is_made_with_an_alias(entry: &str) -> bool {
    matches!(
        entry,
        "Expr.alias"
            | "polars.arg_sort_by"
            | "polars.cum_sum_horizontal"
            | "polars.date"
            | "polars.ones"
            | "polars.row_index"
            | "polars.time"
            | "polars.zeros"
    )
}

/// Whether one of several parts holds `Binary`, each as [`holds_binary`] says of it: a part that
/// does answers for the whole, and otherwise a part that does not say leaves the whole unsaid.
#[must_use]
pub fn any_holds_binary(parts: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut all = Some(false);
    for part in parts {
        match part {
            Some(true) => return Some(true),
            Some(false) => {}
            None => all = None,
        }
    }
    all
}

/// Whether a value of `dtype` holds `Binary` at any depth, and `None` where `dtype` does not say:
/// a `Map` and an extension dtype hold no inner dtype here, and a field whose dtype is not known
/// is written `?`.
#[must_use]
pub fn holds_binary(dtype: &Dtype) -> Option<bool> {
    match dtype {
        Dtype::List(inner) | Dtype::Array(inner, _) => holds_binary(inner),
        Dtype::Struct(fields) => {
            any_holds_binary(fields.iter().map(|field| holds_binary(field.dtype())))
        }
        Dtype::Binary => Some(true),
        // A field of a class alone holds what its class does.
        Dtype::Unclassified { .. } => {
            class_of_unknown_dtype(dtype).and_then(|class| holds_binary(&class.example_dtype()))
        }
        _ => Some(false),
    }
}

/// The rule that forbids `entry` to follow a value of the dtype `receiver`, if one does: Polars
/// panics at execution on `arr.min`, `arr.max` and `reverse` of an `Array` of any inner dtype but
/// integers and floats, on `list.mean` of a `List` of `Float16`, and on the rolling mean, median,
/// quantile, standard deviation and variance of a `Struct`. It panics too on the five methods of
/// `cat` that read the strings of categories, of a value of another dtype, and on `cat.to` of a
/// `Struct`. `cat.to` of a `String`, which Polars takes, is refused with it.
///
/// The refusal is the rule alone: the dtype at fault is the receiver's, which the case line shows
/// with the method.
///
/// The tables never run what a rule refuses, and a document is refused before Polars is asked.
#[must_use]
pub fn forbids_receiver(entry: &str, receiver: &Dtype) -> Option<Rule> {
    match (entry, receiver) {
        ("Expr.arr.min" | "Expr.arr.max" | "Expr.reverse", Dtype::Array(element, _))
            if !is_integer_or_float(element) =>
        {
            Some(Rule::ElementDtypeIsImplemented)
        }
        ("Expr.list.mean", Dtype::List(element)) if **element == Dtype::Float16 => {
            Some(Rule::ElementDtypeIsImplemented)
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
        ) => Some(Rule::RollingValuesAreNotAStruct),
        ("Expr.struct.json_encode", receiver) if holds_binary(receiver) == Some(true) => {
            Some(Rule::JsonEncodeTakesNoBinary)
        }
        (
            "Expr.cat.ends_with"
            | "Expr.cat.len_bytes"
            | "Expr.cat.len_chars"
            | "Expr.cat.slice"
            | "Expr.cat.starts_with",
            receiver,
        ) if !matches!(receiver, Dtype::Categorical(_) | Dtype::Enum(_)) => {
            Some(Rule::CatMethodTakesCategories)
        }
        ("Expr.cat.to", Dtype::String | Dtype::Struct(_)) => Some(Rule::CatToTakesCodes),
        _ => None,
    }
}

/// The rule that forbids `entry` the integers it is given, if one does, with the words that say
/// why: a negative seed, which Python cannot cast to the unsigned integer it passes to Polars,
/// whichever method takes it, a negative `min_samples` of `cumulative_eval`, which Python takes as
/// an unsigned integer too, and a rolling window that needs more samples than it holds, which
/// Polars refuses for `rolling_sum`, `rolling_min`, `rolling_max`, `rolling_mean`,
/// `rolling_median`, `rolling_std`, `rolling_var`, `rolling_quantile` and `rolling_rank`, and
/// `rolling_corr` and `rolling_cov`. A `rolling_quantile`'s window is 2 values where it is not
/// given. `rolling_skew` and `rolling_kurtosis` give null for it. The seed is judged first, for
/// Python checks every argument before it asks Polars, so a `rolling_rank` given a negative seed
/// and more samples than its window holds is refused for the seed.
#[must_use]
pub fn forbids_integers(entry: &str, numbers: &[(&str, i64)]) -> Option<(Rule, String)> {
    if let Some((_, seed)) = numbers.iter().find(|(name, _)| *name == "seed")
        && *seed < 0
    {
        return Some((Rule::SeedIsUnsigned, format!("`seed={seed}`")));
    }
    if entry == "Expr.cumulative_eval"
        && let Some((_, samples)) = numbers.iter().find(|(name, _)| *name == "min_samples")
        && *samples < 0
    {
        return Some((
            Rule::CumulativeEvalMinSamplesIsUnsigned,
            format!("`min_samples={samples}`"),
        ));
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
            .map(|(_, integer)| *integer)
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
/// Polars' for it: `mask` is the Booleans as written, each true, false or unset, and `None` for a
/// call that is given no week mask, which takes Monday to Friday. A mask that is not seven
/// Booleans, or has one that is unset, is refused by Python before Polars is asked; a mask of
/// seven `False` is refused by Polars at execution, whatever the rows are, and not before.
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

/// The rule that forbids the step `unique` the keys it is given, if one does: none, as an empty
/// list and keys that are all selections of no column are, which Polars refuses at execution.
/// `keys` is how many keys Polars is given.
#[must_use]
pub fn forbids_unique_keys(keys: usize) -> Option<(Rule, String)> {
    (keys == 0).then(|| {
        (
            Rule::UniqueKeysAreNotEmpty,
            "at least one key is required in a group_by operation".to_owned(),
        )
    })
}

/// The rule that forbids the step `unique` a key that is a bare integer, float or Boolean, which
/// Python takes as no column, selector or expression. `kind` names its Python type, as Python's
/// words do: `int`, `float` or `bool`.
#[must_use]
pub fn forbids_unique_key_without_dtype(kind: &str) -> (Rule, String) {
    (
        Rule::UniqueKeyIsNotABareValue,
        format!("cannot turn '{kind}' into selector"),
    )
}

/// Whether a column name is a pattern, as Polars and Python read it: a name that starts with `^`
/// and ends with `$` picks the columns it matches, and is no column's name.
#[must_use]
pub fn is_a_pattern(name: &str) -> bool {
    name.starts_with('^') && name.ends_with('$')
}

/// The rule that forbids the step `explode` no column at all: `columns` and `more_columns` name
/// `names` columns in all, which Polars refuses at schema resolution.
#[must_use]
pub fn forbids_explode_without_columns(names: usize) -> Option<(Rule, String)> {
    (names == 0).then(|| {
        (
            Rule::ExplodeTakesAColumn,
            "no columns provided in explode".to_owned(),
        )
    })
}

/// The rule that forbids the step `gather` indices of a class that is not an integer dtype.
#[must_use]
pub fn forbids_gather_indices_of(class: Representative) -> Option<(Rule, String)> {
    let integer = matches!(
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
    (!integer).then(|| {
        (
            Rule::GatherIndicesAreWholeNumbers,
            format!(
                "`gather` indices must have integer dtype, got `{}`",
                class.class_name()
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

/// The rule that forbids the writer entry `entry` a table with the column `name` of `dtype`, with
/// the words that say why. `sink_parquet` writes no `Struct` with no field, at any depth of a
/// `List`, an `Array` or a `Struct`; a `Map` and an extension dtype are not looked inside, since
/// the dtype that the contract gives them holds no inner dtype. `sink_csv` writes no `List`,
/// `Array`, `Struct` or `Duration`, no dtype that the contract does not name, such as a `Map` or
/// an extension dtype, and no `Binary`. `sink_ndjson`
/// writes no `Binary`, at any depth, and is refused a `Map` and an extension dtype too, which can
/// hold one.
#[must_use]
pub fn forbids_written(entry: &str, name: &str, dtype: &Dtype) -> Option<(Rule, String)> {
    let rule = match entry {
        "LazyFrame.sink_parquet" if holds_a_struct_of_no_field(dtype) => {
            Rule::ParquetStructHasAField
        }
        "LazyFrame.sink_csv" if !is_written_to_csv(dtype) => Rule::CsvColumnDtypeIsWritten,
        "LazyFrame.sink_ndjson" if holds_binary(dtype) != Some(false) => {
            Rule::JsonLinesHoldNoBinary
        }
        _ => return None,
    };
    Some((
        rule,
        format!("The column `{name}` is `{}`.", dtype_name(dtype)),
    ))
}

/// The rule that forbids the writer entry `entry` a table of zero columns.
#[must_use]
pub fn forbids_written_without_a_column(entry: &str) -> Option<Rule> {
    (entry == "LazyFrame.sink_csv").then_some(Rule::CsvTableHasAColumn)
}

/// Whether Polars writes a value of `dtype` to a CSV file.
fn is_written_to_csv(dtype: &Dtype) -> bool {
    !matches!(
        dtype,
        Dtype::List(_)
            | Dtype::Array(..)
            | Dtype::Struct(_)
            | Dtype::Duration(_)
            | Dtype::Binary
            | Dtype::Unclassified { .. }
    )
}

fn holds_a_struct_of_no_field(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::List(inner) | Dtype::Array(inner, _) => holds_a_struct_of_no_field(inner),
        Dtype::Struct(fields) => {
            fields.is_empty()
                || fields
                    .iter()
                    .any(|field| holds_a_struct_of_no_field(field.dtype()))
        }
        _ => false,
    }
}

/// Whether `match_to_schema` casts a column of `incoming` to `target`: see
/// [`forbids_matched_dtype`].
fn matches_by_cast(
    incoming: &Dtype,
    target: &Dtype,
    integer_upcast: bool,
    float_upcast: bool,
) -> bool {
    match (incoming, target) {
        _ if incoming == target => true,
        (Dtype::Null, _) => true,
        (Dtype::List(incoming), Dtype::List(target)) => {
            matches_by_cast(incoming, target, integer_upcast, float_upcast)
        }
        (Dtype::Datetime(unit, zone), Dtype::Datetime(target_unit, target_zone)) => {
            unit == target_unit
                && zone.as_deref().unwrap_or("UTC") == target_zone.as_deref().unwrap_or("UTC")
        }
        (Dtype::Float16, Dtype::Float32 | Dtype::Float64) | (Dtype::Float32, Dtype::Float64) => {
            float_upcast
        }
        _ => match (integer_bits(incoming), integer_bits(target)) {
            // A signed target of more bits holds every value, and an unsigned one only those of
            // an unsigned dtype.
            (Some((signed, bits)), Some((target_signed, target_bits))) => {
                integer_upcast && target_bits > bits && (target_signed || !signed)
            }
            _ => false,
        },
    }
}

/// Whether `dtype` is a signed integer dtype and how many bits it holds, `None` where it is no
/// integer dtype.
const fn integer_bits(dtype: &Dtype) -> Option<(bool, u8)> {
    Some(match dtype {
        Dtype::Int8 => (true, 8),
        Dtype::Int16 => (true, 16),
        Dtype::Int32 => (true, 32),
        Dtype::Int64 => (true, 64),
        Dtype::Int128 => (true, 128),
        Dtype::UInt8 => (false, 8),
        Dtype::UInt16 => (false, 16),
        Dtype::UInt32 => (false, 32),
        Dtype::UInt64 => (false, 64),
        Dtype::UInt128 => (false, 128),
        _ => return None,
    })
}

/// The rule that forbids `match_to_schema` the column `name` of the dtype `incoming` where `schema`
/// gives it `target`, if one does; `integer_upcast` and `float_upcast` say that `integer_cast` and
/// `float_cast` are `upcast`. Polars gives the column as it is where the two are one dtype, and
/// casts it from `Null`, from a `Datetime` of the same time unit whose time zone is the same where
/// a naive one counts as `UTC`, to an integer dtype that holds every value of `incoming`, to a
/// wider float, and a `List` by its inner dtype, at every depth. `target` is a dtype that a step
/// document writes. For other targets, such as `Array`, `Decimal` and `Struct`, this function
/// allows only a column that already has the dtype, although Polars also casts some of them.
#[must_use]
pub fn forbids_matched_dtype(
    name: &str,
    incoming: &Dtype,
    target: &Dtype,
    integer_upcast: bool,
    float_upcast: bool,
) -> Option<(Rule, String)> {
    let read = with_class_examples(incoming);
    (!matches_by_cast(&read, target, integer_upcast, float_upcast)).then(|| {
        let (column, given) = (dtype_name(incoming), dtype_name(target));
        // Two dtypes of categories are of one name, so their categories say what differs.
        let words = match clash_of(incoming, target) {
            Some((_, differ)) if column == given => {
                format!("column \"{name}\" is `{column}`, and `schema` gives another: {differ}")
            }
            _ => format!("column \"{name}\" is `{column}`, and `schema` gives `{given}`"),
        };
        (Rule::MatchedColumnCastsToItsDtype, words)
    })
}

/// The rule that forbids `match_to_schema` under `missing_columns` `raise` the columns `names` of
/// `schema`, which the table lacks.
#[must_use]
pub fn forbids_missing_columns(names: &[&str]) -> (Rule, String) {
    (
        Rule::SchemaColumnsAreInTheTable,
        format!("the table has no column {}", quoted(names)),
    )
}

/// The rule that forbids `match_to_schema` under `extra_columns` `raise` the columns `names` of
/// the table, which `schema` lacks.
#[must_use]
pub fn forbids_extra_columns(names: &[&str]) -> (Rule, String) {
    (
        Rule::TableColumnsAreInTheSchema,
        format!("`schema` has no column {}", quoted(names)),
    )
}

/// The names, each between double quotes, one after another.
fn quoted(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    quoted.join(", ")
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

/// The rule that forbids the step `unpivot` a name for the column it adds that is a column of the
/// table or the name of the other.
#[must_use]
pub fn forbids_unpivot_name(name: &str) -> (Rule, String) {
    (
        Rule::UnpivotNamesMeetNoColumn,
        format!("duplicate column name '{name}'"),
    )
}

/// The rule that forbids `update` the keys it is given, if one does, with the parameter it is
/// said at: `on` beside `left_on` or `right_on`, which Python ignores beside `on`; one of
/// `left_on` and `right_on` alone, which Python refuses; `left_on` and `right_on` of two lengths;
/// and a name written twice in one parameter. Each parameter holds the names it gives, or `None`
/// where the step does not give it.
#[must_use]
pub fn forbids_update_keys(
    on: Option<&[String]>,
    left_on: Option<&[String]>,
    right_on: Option<&[String]>,
) -> Option<(&'static str, Rule, String)> {
    let paired = |parameter, said: String| Some((parameter, Rule::UpdateKeysArePaired, said));
    let beside_on = if left_on.is_some() {
        Some("left_on")
    } else if right_on.is_some() {
        Some("right_on")
    } else {
        None
    };
    if let (Some(_), Some(parameter)) = (on, beside_on) {
        return paired(
            parameter,
            "cannot use 'on' in conjunction with 'left_on' or 'right_on'".to_owned(),
        );
    }
    match (left_on, right_on) {
        (Some(_), None) => {
            return paired("left_on", "missing join columns for right frame".to_owned());
        }
        (None, Some(_)) => {
            return paired("right_on", "missing join columns for left frame".to_owned());
        }
        (Some(left), Some(right)) if left.len() != right.len() => {
            return paired(
                "right_on",
                format!(
                    "the number of columns given as join key (left: {}, right:{}) should be equal",
                    left.len(),
                    right.len()
                ),
            );
        }
        _ => {}
    }
    [("on", on), ("left_on", left_on), ("right_on", right_on)]
        .into_iter()
        .find_map(|(parameter, names)| {
            let names = names?;
            let twice = names
                .iter()
                .enumerate()
                .find(|(at, name)| names[..*at].contains(name))?;
            Some((
                parameter,
                Rule::UpdateKeyNamesAreNotRepeated,
                format!("`{parameter}` writes `{}` twice", twice.1),
            ))
        })
}

/// The names a `join_asof` gives for its keys and its `by` columns, by parameter: a key only
/// by whether it is given.
#[derive(Debug, Clone, Copy, Default)]
pub struct AsofNames<'names> {
    /// Whether `on` is given.
    pub on: bool,
    /// Whether `left_on` is given.
    pub left_on: bool,
    /// Whether `right_on` is given.
    pub right_on: bool,
    /// The names of `by`, where it is given.
    pub by: Option<&'names [String]>,
    /// The names of `by_left`, where it is given.
    pub by_left: Option<&'names [String]>,
    /// The names of `by_right`, where it is given.
    pub by_right: Option<&'names [String]>,
}

/// The rule that forbids `join_asof` the keys and `by` columns it is given, if one does, with the
/// parameter it is said at, or `None` where no parameter is given at all.
#[must_use]
pub fn forbids_asof_keys(given: AsofNames<'_>) -> Option<(Option<&'static str>, Rule, String)> {
    let paired =
        |parameter, said: &str| Some((parameter, Rule::AsofKeysArePaired, said.to_owned()));
    if given.on {
        if given.left_on {
            return paired(Some("left_on"), "`left_on` is given beside `on`");
        }
        if given.right_on {
            return paired(Some("right_on"), "`right_on` is given beside `on`");
        }
    } else {
        match (given.left_on, given.right_on) {
            (true, false) => {
                return paired(Some("left_on"), "`left_on` is given without `right_on`");
            }
            (false, true) => {
                return paired(Some("right_on"), "`right_on` is given without `left_on`");
            }
            (false, false) => {
                return paired(None, "neither `on` nor `left_on` and `right_on` is given");
            }
            (true, true) => {}
        }
    }
    if given.by.is_some() {
        if given.by_left.is_some() {
            return paired(Some("by_left"), "`by_left` is given beside `by`");
        }
        if given.by_right.is_some() {
            return paired(Some("by_right"), "`by_right` is given beside `by`");
        }
    } else {
        match (given.by_left, given.by_right) {
            (Some(_), None) => {
                return paired(Some("by_left"), "`by_left` is given without `by_right`");
            }
            (None, Some(_)) => {
                return paired(Some("by_right"), "`by_right` is given without `by_left`");
            }
            (Some(left), Some(right)) if left.len() != right.len() => {
                return paired(
                    Some("by_right"),
                    &format!(
                        "`by_left` names {} and `by_right` {}",
                        left.len(),
                        right.len()
                    ),
                );
            }
            _ => {}
        }
    }
    None
}

/// The rule that forbids `by` columns of `join_asof` that are paired `left` with `right`, of one
/// length, where a name written twice on one side is not paired with one name of the other.
#[must_use]
pub fn forbids_asof_by_names(left: &[String], right: &[String]) -> Option<(Rule, String)> {
    let pairs: Vec<(&String, &String)> = left.iter().zip(right).collect();
    pairs.iter().enumerate().find_map(|(at, (first, second))| {
        pairs[..at].iter().find_map(|(held_first, held_second)| {
            if (first == held_first) == (second == held_second) {
                return None;
            }
            let twice = if first == held_first { first } else { second };
            Some((
                Rule::AsofByNamesArePairedOnce,
                format!("`{twice}` is paired with two names"),
            ))
        })
    })
}

/// What `join_asof` is given as `tolerance`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AsofTolerance<'text> {
    /// An integer.
    Integer(i64),
    /// A float.
    Float(f64),
    /// A duration string.
    Duration(&'text str),
    /// `True` or `False`.
    Boolean,
}

/// What `join_asof` reads of a key: its class, whether it is nested, and for a `Decimal` its
/// scale. The class is `None` where the dtype is not known or no class stands for it.
#[derive(Debug, Clone, Copy, Default)]
pub struct AsofKey {
    /// The class of the key.
    pub class: Option<Representative>,
    /// Whether the key is a `List`, an `Array` or a `Struct`, which has no class where its
    /// elements or fields are nested.
    pub nested: bool,
    /// The scale of the `Decimal` the key is.
    pub scale: Option<usize>,
}

impl AsofKey {
    /// Whether the dtype of the key is known.
    #[must_use]
    pub const fn is_known(self) -> bool {
        self.class.is_some() || self.nested
    }

    const fn is_nested_or_null(self) -> bool {
        self.nested
            || matches!(
                self.class,
                Some(
                    Representative::Null
                        | Representative::Struct
                        | Representative::List(_)
                        | Representative::Array(_)
                )
            )
    }

    const fn has_no_distance(self) -> bool {
        matches!(
            self.class,
            Some(
                Representative::Boolean
                    | Representative::String
                    | Representative::Binary
                    | Representative::Categorical
            )
        )
    }

    const fn is_temporal(self) -> bool {
        matches!(
            self.class,
            Some(
                Representative::Date
                    | Representative::Time
                    | Representative::Datetime
                    | Representative::DatetimeZoned
                    | Representative::Duration
            )
        )
    }

    const fn is_float(self) -> bool {
        matches!(
            self.class,
            Some(Representative::Float16 | Representative::Float32 | Representative::Float64)
        )
    }
}

/// The rule that forbids `join_asof` the value of `tolerance`, whatever its keys are: a Boolean,
/// and a negative integer or float.
#[must_use]
pub fn forbids_asof_tolerance(tolerance: AsofTolerance<'_>) -> Option<(Rule, String)> {
    let negative = |said: String| Some((Rule::AsofToleranceIsADistance, said));
    match tolerance {
        AsofTolerance::Boolean => negative("`tolerance` is a `Boolean`".to_owned()),
        AsofTolerance::Integer(amount) if amount < 0 => negative(format!("`{amount}` is negative")),
        AsofTolerance::Float(amount) if amount < 0.0 => negative(format!("`{amount}` is negative")),
        _ => None,
    }
}

/// The rule that forbids `join_asof` the key `key` beside `tolerance` and `strategy="nearest"`, as
/// `nearest` says, and `by` columns, as `by` says. A key whose dtype is not known is refused
/// where the step is one that panics or gives wrong rows for some dtype.
#[must_use]
pub fn forbids_asof_key(
    key: AsofKey,
    tolerance: Option<AsofTolerance<'_>>,
    nearest: bool,
    by: bool,
) -> Option<(Rule, String)> {
    let unknown = "the dtype of the key is not known";
    if key.is_nested_or_null() {
        return Some((
            Rule::AsofKeyIsOrdered,
            "the key is `Null` or nested".to_owned(),
        ));
    }
    if let Some(tolerance) = tolerance {
        let duration = matches!(tolerance, AsofTolerance::Duration(_));
        if !key.is_known() {
            return Some((Rule::AsofToleranceFitsTheKey, unknown.to_owned()));
        }
        if key.has_no_distance() {
            return Some((
                Rule::AsofToleranceFitsTheKey,
                "the key has no distance".to_owned(),
            ));
        }
        if duration && !key.is_temporal() {
            return Some((
                Rule::AsofToleranceFitsTheKey,
                "the key is not temporal".to_owned(),
            ));
        }
        if !duration {
            if key.class == Some(Representative::Decimal) && key.scale != Some(0) {
                let said = match key.scale {
                    Some(scale) => format!("the key is a `Decimal` of scale {scale}"),
                    None => "the scale of the `Decimal` key is not known".to_owned(),
                };
                return Some((Rule::AsofToleranceIsNotScaled, said));
            }
            if let AsofTolerance::Float(amount) = tolerance
                && !key.is_float()
                && amount >= TWO_TO_THE_128
            {
                return Some((
                    Rule::AsofToleranceIsADistance,
                    format!("`{amount:e}` is `2^128` or more beside a key that is no float"),
                ));
            }
        }
    }
    if nearest && (key.has_no_distance() || (by && !key.is_known())) {
        let said = if key.is_known() {
            "the key has no distance"
        } else {
            unknown
        };
        return Some((Rule::AsofNearestNeedsADistance, said.to_owned()));
    }
    None
}

/// The smallest float Polars cannot read as the distance of two integers, `2^128`.
const TWO_TO_THE_128: f64 = 340_282_366_920_938_463_463_374_607_431_768_211_456.0;

/// The rule that forbids `join_asof` the one `by` column of the dtype `dtype`, where it is nested.
#[must_use]
pub fn forbids_asof_nested_by(dtype: &Dtype) -> Option<(Rule, String)> {
    matches!(dtype, Dtype::List(_) | Dtype::Array(..) | Dtype::Struct(_)).then(|| {
        (
            Rule::AsofByColumnIsNotNestedAlone,
            format!("the `by` column is {dtype}"),
        )
    })
}

/// The rule that forbids `join_asof` a pair of `by` columns of the dtypes `left` and `right`.
#[must_use]
pub fn forbids_asof_by_dtypes(left: &Dtype, right: &Dtype) -> Option<(Rule, String)> {
    (left != right).then(|| {
        // Polars writes two `Enum`s, and two `Categorical`s of other categories, alike.
        let said = match clash_of(left, right) {
            Some((_, differ)) => differ,
            None => format!("{left} and {right}"),
        };
        (
            Rule::AsofByColumnsShareADtype,
            format!("the two columns are {said}"),
        )
    })
}

/// The supertype of the dtype `held` of the columns an unpivot has turned into rows so far and the
/// dtype `next` of the column after them, where one of them is `Null`, `Binary`, `Categorical` or
/// `Enum`, or they hold categories that clash; `None` where neither is, which the tables judge as
/// `polars.coalesce` of the two. Polars finds the dtype of the one column of values by taking the
/// dtype of each column, in the order the step names them, with the dtype it found for the columns
/// before it, beginning with `Null`, so that a step of any number of columns is judged one column
/// at a time. The supertype of `Null` and any dtype is that dtype. `Binary`, `Categorical` and
/// `Enum` have a supertype only with `String`, `Null` and their own dtype: `String` beside
/// `Binary` gives `Binary` and `String` beside `Categorical` or `Enum` gives `String`, whichever
/// comes first, and a numeric, `Boolean`, `Date`, `Datetime`, `Decimal`, `List`, `Array` or
/// `Struct` dtype, another of the three, or a `Categorical` or an `Enum` of other categories, has
/// no supertype with them. A dtype the walk does not know is judged by no rule: `None`.
///
/// # Errors
///
/// The rule that forbids the step and Polars' words, where the two dtypes have no supertype.
#[must_use]
pub fn unpivot_string_supertype(
    held: &Dtype,
    next: &Dtype,
) -> Option<Result<Dtype, (Rule, String)>> {
    string_supertype(Rule::UnpivotValuesShareADtype, held, next)
}

/// The supertype of the dtypes `right` and `left` of a column that both tables of `update` hold,
/// that of the second table first, as Python gives them to `coalesce`, where one of them is
/// `Null`, `Binary`, `Categorical` or `Enum`; `None` where neither is, which the tables judge as
/// `polars.coalesce` of the two. It is judged as [`unpivot_string_supertype`] judges two dtypes.
///
/// # Errors
///
/// The rule that forbids the step and Polars' words, where the two dtypes have no supertype.
#[must_use]
pub fn update_string_supertype(
    right: &Dtype,
    left: &Dtype,
) -> Option<Result<Dtype, (Rule, String)>> {
    string_supertype(Rule::UpdateColumnsShareADtype, right, left)
}

/// The rule that forbids `update` two columns that are `Struct`s, or lists or arrays of them, of
/// other field names: Python takes the supertype of the two with `coalesce`, which Polars finds by
/// the fields of both, and then refuses to put a `Struct` of other fields in the column it has
/// planned, where the rows run, or gives the other table's columns in another order.
#[must_use]
pub fn forbids_update_fields(right: &Dtype, left: &Dtype) -> Option<(Rule, String)> {
    fn of_other_fields(right: &Dtype, left: &Dtype) -> bool {
        match (right, left) {
            // A `Struct` of no field takes the fields of the other.
            (Dtype::Struct(one), Dtype::Struct(other)) if one.is_empty() || other.is_empty() => {
                false
            }
            (Dtype::Struct(one), Dtype::Struct(other)) => {
                one.len() != other.len()
                    || one.iter().any(|field| {
                        other
                            .iter()
                            .find(|held| held.name() == field.name())
                            .is_none_or(|held| of_other_fields(field.dtype(), held.dtype()))
                    })
            }
            (
                Dtype::List(one) | Dtype::Array(one, _),
                Dtype::List(other) | Dtype::Array(other, _),
            ) => of_other_fields(one, other),
            _ => false,
        }
    }
    of_other_fields(right, left).then(|| {
        (
            Rule::UpdateColumnsShareADtype,
            format!("failed to determine supertype of {right} and {left}"),
        )
    })
}

/// The supertype of `held` and `next` where one of them is `Null`, `Binary`, `Categorical` or
/// `Enum`, or they hold categories that clash, and `rule` where the two have none.
pub(super) fn string_supertype(
    rule: Rule,
    held: &Dtype,
    next: &Dtype,
) -> Option<Result<Dtype, (Rule, String)>> {
    if *next == Dtype::Null {
        return Some(Ok(held.clone()));
    }
    if *held == Dtype::Null {
        return Some(Ok(next.clone()));
    }
    let refused = || {
        Err((
            rule,
            format!("failed to determine supertype of {held} and {next}"),
        ))
    };
    if categories_clash(held, next) {
        return Some(refused());
    }
    // The supertype of a `String`-like dtype `own` and another dtype: `String` for a `Categorical`
    // and an `Enum`, `Binary` for a `Binary`.
    let with_other = |own: &Dtype, other: &Dtype| match other {
        // A field of a class alone is of no dtype but one of its class, none of which is `own`'s.
        Dtype::Unclassified { .. } if class_of_unknown_dtype(other).is_some() => Some(refused()),
        Dtype::Unclassified { .. } => None,
        Dtype::String => Some(Ok(if *own == Dtype::Binary {
            Dtype::Binary
        } else {
            Dtype::String
        })),
        other if other == own => Some(Ok(own.clone())),
        _ => Some(refused()),
    };
    match (held, next) {
        (own @ (Dtype::Categorical(_) | Dtype::Enum(_)), other)
        | (other, own @ (Dtype::Categorical(_) | Dtype::Enum(_))) => with_other(own, other),
        (Dtype::Binary, other) | (other, Dtype::Binary) => with_other(&Dtype::Binary, other),
        _ => None,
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

/// What `reinterpret` is given: whether `signed` is, as a Boolean and not as `None`, and whether a
/// dtype is, whether the tables have a class of it or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReinterpretGiven {
    /// Whether `signed` is given a Boolean.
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

/// What `sample` is given: whether `n` is, and whether a `fraction` is, a null literal counting as
/// given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleGiven {
    /// Whether `n` is given.
    pub n: bool,
    /// Whether a `fraction` is given.
    pub fraction: bool,
}

/// The rule that forbids `sample` what it is given, if one does, with Python's words: both `n` and
/// a `fraction`.
#[must_use]
pub fn forbids_sample_given(given: SampleGiven) -> Option<(Rule, String)> {
    (given.n && given.fraction).then(|| {
        (
            Rule::SampleTakesNOrAFraction,
            "cannot specify both `n` and `fraction`".to_owned(),
        )
    })
}

/// What a shift is filled with, as far as the rule reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftFill<'a> {
    /// A numeric literal without an explicit dtype, which Polars keeps dynamic.
    LiteralWithoutDtype,
    /// A value of a class of the tables, a null given a dtype among them, of which the caller holds
    /// the class alone.
    Class(Representative),
    /// A value of a class of the tables, of which the caller holds the dtype with every part of it:
    /// its time unit, time zone, width, precision, scale, categories and fields. Its class is the
    /// dtype's.
    Dtype(&'a Dtype),
}

/// The rule that forbids `shift` the fill it is given beside what it shifts, a value of the class
/// `shifted`, if one does: the two have no supertype. Polars' development branch refuses such a
/// pair at schema resolution, all but a struct shifted with a literal without an explicit dtype, an
/// upcast it marks to raise an error in 3.0; Polars 2.2.0 does not refuse them at schema
/// resolution, and refuses some, panics on some and gives a column for others at execution. A list,
/// an array or a struct has one with a value of a class of the tables, which the tables judge, and
/// with no literal without an explicit dtype; `Binary`, `Categorical` or `Enum` has one with
/// `String`, `Null` and a value of its own dtype, and with no numeric, `Boolean`, `Decimal`,
/// `Date`, `Time`, `Datetime`, `Duration`, `List`, `Array` or `Struct` dtype; and a value of such a
/// dtype fills `String`, `Null` and its own dtype, and no other, a nested one included. The tables
/// judge the other fills of a class beside a class, and the categories of two of one class are the
/// rule `categories-are-the-same`'s.
///
/// The clause names the fill, which the case line does not show: a dtype is written with its time
/// unit, time zone, width, precision and fields, and a class alone as Polars names the class.
#[must_use]
pub fn forbids_shift_fill(shifted: Representative, fill: ShiftFill<'_>) -> Option<(Rule, String)> {
    // The dtypes that have a supertype with their own, `String` and `Null` alone.
    let is_own = |class: Representative| {
        matches!(
            class,
            Representative::Binary | Representative::Categorical | Representative::Enum
        )
    };
    let refused = match fill {
        ShiftFill::LiteralWithoutDtype => {
            is_own(shifted)
                || matches!(
                    shifted,
                    Representative::List(_) | Representative::Array(_) | Representative::Struct
                )
        }
        ShiftFill::Class(_) | ShiftFill::Dtype(_) => {
            // A dtype that has no class is not one the tables judge, and the rule leaves it to
            // them.
            let class = match fill {
                ShiftFill::Dtype(dtype) => Representative::of(dtype),
                ShiftFill::Class(class) => Some(class),
                ShiftFill::LiteralWithoutDtype => None,
            };
            class.is_some_and(|class| {
                let takes_any =
                    |class| matches!(class, Representative::String | Representative::Null);
                !takes_any(class)
                    && !takes_any(shifted)
                    && (is_own(class) || is_own(shifted))
                    && class != shifted
            })
        }
    };
    // The shifted dtype is the case's; the fill's is not, so the clause names it.
    let fill_words = match fill {
        ShiftFill::LiteralWithoutDtype => "a literal without an explicit dtype".to_owned(),
        ShiftFill::Class(class) => format!("`{}`", class.class_name()),
        ShiftFill::Dtype(dtype) => format!("`{}`", dtype_name(dtype)),
    };
    refused.then(|| {
        (
            Rule::ShiftFillMeetsTheShiftedDtype,
            format!("`fill_value` is {fill_words}"),
        )
    })
}

/// The rule that forbids a call the Booleans it is given for each key, if one does, with Python's
/// words: `booleans` are those written as a list literal, each true, false or unset, for `keys`
/// keys, and `parameter` and `of` the names of the parameter of Booleans and of the parameter that
/// holds the keys. A list of another length is refused by `extend_bool`, and one that holds a
/// Boolean that is unset by the binding, before Polars is asked.
#[must_use]
pub fn forbids_per_key_booleans(
    parameter: &str,
    of: &str,
    booleans: &[Option<bool>],
    keys: usize,
) -> Option<(Rule, String)> {
    if booleans.len() != keys {
        return Some((
            Rule::KeyFlagsAreOneForEachKey,
            format!(
                "the length of `{parameter}` ({}) does not match the length of `{of}` ({keys})",
                booleans.len()
            ),
        ));
    }
    booleans.contains(&None).then(|| {
        (
            Rule::KeyFlagsAreOneForEachKey,
            "'None' is not an instance of 'bool'".to_owned(),
        )
    })
}

/// The rule that forbids `set_sorted` the Booleans it is given, if one does, with the parameter
/// that holds them and Python's words: `descending` and `nulls_last` are those written as a list
/// literal, each true, false or unset, for `columns` columns. The binding refuses a Boolean that is
/// unset in either list before it compares a length, `descending` before `nulls_last`, and takes a
/// list of one Boolean for any count of columns.
#[must_use]
pub fn forbids_sorted_booleans(
    descending: Option<&[Option<bool>]>,
    nulls_last: Option<&[Option<bool>]>,
    columns: usize,
) -> Option<(&'static str, Rule, String)> {
    let lists = [("descending", descending), ("nulls_last", nulls_last)];
    let refused = |parameter, said| Some((parameter, Rule::KeyFlagsAreOneForEachKey, said));
    for (parameter, list) in lists {
        if list.is_some_and(|booleans| booleans.contains(&None)) {
            return refused(parameter, "'None' is not an instance of 'bool'".to_owned());
        }
    }
    for (parameter, list) in lists {
        if list.is_some_and(|booleans| booleans.len() != 1 && booleans.len() != columns) {
            return refused(
                parameter,
                format!(
                    "`set_sorted` expects the same amount of `columns` as `{parameter}` values."
                ),
            );
        }
    }
    None
}

/// The rule that forbids `entry`, which makes windows over an index, the `index_column` `index`,
/// if one does, where `dtype` is the dtype of the column in the table that the entry reads, or
/// `None` where the table has no column of the name. `entry` is a step that groups by windows or
/// `Expr.rolling`.
#[must_use]
pub fn forbids_window_index(
    entry: &str,
    index: &str,
    dtype: Option<&Dtype>,
) -> Option<(Rule, String)> {
    if is_a_pattern(index) || index == "*" {
        return Some((
            Rule::WindowIndexIsAColumn,
            format!("`{index}` is a pattern"),
        ));
    }
    let Some(dtype) = dtype else {
        return Some((Rule::WindowIndexIsAColumn, format!("\"{index}\" not found")));
    };
    let taken = matches!(
        dtype,
        Dtype::Date | Dtype::Datetime(..) | Dtype::Int32 | Dtype::Int64
    ) || (matches!(entry, "LazyFrame.rolling" | EXPR_ROLLING)
        && matches!(dtype, Dtype::UInt32 | Dtype::UInt64));
    (!taken).then(|| {
        (
            Rule::WindowIndexIsADateOrInteger,
            format!("column `{index}` ({})", dtype_name(dtype)),
        )
    })
}

/// The rule that forbids `group_by_dynamic` the word `start_by` beside an index column of
/// `dtype`, if one does: a weekday places the windows of a `Date` or a `Datetime` alone.
#[must_use]
pub fn forbids_weekday_start(start_by: &str, dtype: &Dtype) -> Option<(Rule, String)> {
    (!matches!(start_by, "window" | "datapoint")
        && !matches!(dtype, Dtype::Date | Dtype::Datetime(..)))
    .then(|| {
        (
            Rule::WeekdayStartNeedsADate,
            format!("`start_by` is `{start_by}` beside {}", dtype_name(dtype)),
        )
    })
}

/// The rule that forbids a window grouping a key of the result length `result_length`, if one
/// does: each key gives one value for each row.
#[must_use]
pub fn forbids_window_key(result_length: ResultLength) -> Option<(Rule, String)> {
    let given = match result_length {
        ResultLength::FrameLength => return None,
        ResultLength::Scalar => "a key is a scalar",
        ResultLength::Counted => "a key gives a counted number of values",
    };
    Some((Rule::WindowKeyGivesEachRowAValue, given.to_owned()))
}

/// The rule that forbids the step `set_sorted` the first column it names, which the table lacks.
#[must_use]
pub fn forbids_first_sorted_column(name: &str) -> (Rule, String) {
    (
        Rule::FirstSortedColumnIsInTheTable,
        format!("\"{name}\" not found"),
    )
}

/// The rule that forbids `entry` the options of a method that finds many patterns at once, if one
/// does: matches that overlap are not asked for together with the leftmost match, which Python
/// refuses before it asks Polars.
#[must_use]
pub fn forbids_overlapping_with_leftmost(
    entry: &str,
    options: &[(&str, &str)],
) -> Option<(Rule, String)> {
    if !matches!(
        entry,
        "Expr.str.extract_many" | "Expr.str.find_many" | "Expr.bin.find_many"
    ) {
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

/// A list of strings that `replace_many` is given, as the rules read it where it is a list literal
/// written with `polars.lit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringListLiteral {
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

/// The rule that forbids `replace_many` the two lists of strings it is given, where both are list
/// literals written with `polars.lit`, in the order Polars checks them: a null list on either side
/// gives nulls whatever the other holds and is checked no further; otherwise what replaces is one
/// string or as many as the patterns it replaces, and then no null is among them, where the single
/// null of a list of one that replaces no pattern is broadcast to zero patterns. A list that an
/// expression gives is no list literal, and the rule reads none. For an expression of the table's
/// columns the rows decide whether it is empty, a null list, how long it is and whether a null
/// stands in it, and Polars accepts the pair for some rows whatever the other list is. An
/// expression may also give the same list on every table, as a list literal taken as its first
/// value does, which the rule could read and does not, a gap of the walk (#258). The rule judges no
/// pair of which one is an expression and leaves it to Polars.
#[must_use]
pub fn forbids_replacement_lists(
    patterns: StringListLiteral,
    replacements: StringListLiteral,
) -> Option<(Rule, String)> {
    let (
        StringListLiteral::List {
            len: patterns_len,
            null: patterns_null,
        },
        StringListLiteral::List {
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
                "`replace_with` holds {replacements_len} strings and `patterns` holds {patterns_len}"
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
/// and `alpha`, and the one given is in the range of its way. `floats` are the floats the call is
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
                .map(|(_, float)| (way, *float))
        })
        .collect();
    alpha_of(&given)
        .err()
        .map(|said| (Rule::EwmDecayIsValid, said))
}

/// The rule that forbids `entry` what it is given to parse a string as a temporal value, a
/// `Decimal` or an integer, if one does, with the words that say why. Each holds whatever the
/// string is, on a table with rows or none, or is Python's own, made before Polars is asked:
///
/// - an exact format of a `Date` or a `Datetime`, which Polars compiles before it reads a row;
/// - the dtype `strptime` is given, which Python reads to choose the method it calls, and the
///   format it passes to that method;
/// - the scale of a `Decimal`, which Python passes on as an unsigned integer and Polars holds to
///   the 38 digits of the `Decimal` it makes;
/// - the base of an integer, where it is a literal, which Polars casts to `UInt32` and parses a
///   string in from 2 to 36 alone;
/// - `*` as the time zone of a `Datetime` parsed with a format that holds no offset, which Polars
///   refuses, whatever the string, at schema resolution where the format is given, and at execution
///   where it infers the format.
///
/// `options` are the words of the Boolean options and of the dtype, by their parameters, as the
/// walk reads them of the call, where a Boolean option not given is its default.
#[must_use]
pub fn forbids_conversion(
    entry: &str,
    names: &[(&str, &str)],
    numbers: &[(&str, i64)],
    constants: &[(&str, Constant)],
    options: &[(&str, &str)],
    time_zones: &[(&str, Option<&str>)],
    parsed_dtype: Option<&Dtype>,
) -> Option<(Rule, String)> {
    let word = |name: &str| {
        options
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, word)| *word)
    };
    let of_a_format = |reading: TemporalParse| {
        let format = names.iter().find(|(name, _)| *name == "format")?.1;
        reading
            .forbids_format(format, word("exact") != Some("false"))
            .map(|said| (Rule::TimeFormatIsReadable, said.to_owned()))
    };
    // A `Datetime` in nanoseconds that a format with no year makes, which Polars parses as the
    // year 1.
    let in_nanoseconds = || {
        let format = names.iter().find(|(name, _)| *name == "format")?.1;
        forbids_nanoseconds_without_a_year(parsed_dtype?, format, word("exact") != Some("false"))
            .map(|said| (Rule::NanosecondMomentHasAYear, said.to_owned()))
    };
    match entry {
        // The form is one the catalogue omits as deprecated, whatever it is set to.
        "polars.concat" | "polars.union" => word("strict")
            .filter(|word| *word != "unset")
            .map(|_| (Rule::ConcatTakesNoStrict, "`strict` is given".to_owned())),
        "Expr.str.to_date" => of_a_format(TemporalParse::Date),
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
                        "`time_zone=\"*\"` without an offset directive such as `%z` in \
                         `format`"
                            .to_owned(),
                    )
                })
                .or_else(|| of_a_format(TemporalParse::datetime(None, None)))
                .or_else(in_nanoseconds)
        }
        "Expr.str.strptime" => {
            let dtype = Representative::from_name(word("dtype")?)
                .map_or(Dtype::Null, Representative::example_dtype);
            match TemporalParse::of_dtype(&dtype) {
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
                .integer()?;
            forbids_base(base).map(|said| (Rule::IntegerBaseIsInRange, said))
        }
        _ => None,
    }
}

/// The rule that says a key a method follows must be given as many values as the values the
/// method follows: the one of the rolling methods, which Polars holds to only where the values it
/// follows hold any, or the one of the other methods of a key, `ewm_mean_by`, `ewm_sum_by` and
/// `interpolate_by`, which Polars holds to the count of the values without exception.
#[must_use]
pub fn key_count_rule(entry: &str) -> Rule {
    if entry.starts_with("Expr.rolling_") {
        Rule::RollingKeyMatchesTheValues
    } else {
        Rule::KeyMatchesTheValues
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

/// Whether a set of two lists, which gives the list of the elements both are made of, finds a
/// supertype of its inner dtypes that its kernel has no implementation for, so that it panics at
/// execution: `first` and `second` are the inner dtypes of the two lists, and a null column is a
/// list of nulls as it stands. Polars casts the inner dtypes of two lists to their supertype. The
/// kernel has none for a struct, and the supertype is a struct where a numeric inner dtype is
/// beside a struct of one field, where a null is beside any struct, and where two structs have the
/// same names of fields, in the order of either and of any dtypes, for it merges structs by their
/// names. The supertype of `String` and a struct is `String`, and a `Datetime`, a `Boolean`, a
/// binary or a list has no supertype with a struct, which Polars refuses with an error, as it
/// refuses a numeric value beside a struct of two fields or more, and two structs of other names,
/// at execution. The kernel has none either for the inner dtype `Null` beside a null, a list or an
/// array, where the supertype is the other dtype.
#[must_use]
pub fn supertype_has_no_kernel(first: &Dtype, second: &Dtype) -> bool {
    fn is_integer_or_float(dtype: &Dtype) -> bool {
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
        (numeric, Dtype::Struct(fields)) | (Dtype::Struct(fields), numeric) => {
            is_integer_or_float(numeric) && fields.len() == 1
        }
        _ => false,
    }
}

/// The inner dtype of a list or an array, `None` for another dtype, and a null column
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
///
/// The clause names the dtype given, `argument`, as `dtype_name` writes it.
#[must_use]
pub fn forbids_argument(
    entry: &str,
    parameter: &str,
    receiver: &Dtype,
    argument: &Dtype,
) -> Option<(Rule, String)> {
    forbids_argument_naming(entry, parameter, receiver, argument, &dtype_name)
}

/// The rule that forbids `entry` to be given an argument of the class `argument` for `parameter`
/// after a value of the class `receiver`, which [`forbids_argument`] judges of the dtypes the
/// tables were measured on. Where the caller holds the classes alone, the clause names the class
/// given, as [`Representative::class_name`] writes it, and no time unit, time zone, precision,
/// width or field that the case did not give.
#[must_use]
pub fn forbids_argument_of_classes(
    entry: &str,
    parameter: &str,
    receiver: Representative,
    argument: Representative,
) -> Option<(Rule, String)> {
    forbids_argument_naming(
        entry,
        parameter,
        &receiver.example_dtype(),
        &argument.example_dtype(),
        &|dtype| {
            Representative::of(dtype).map_or_else(|| dtype_name(dtype), Representative::class_name)
        },
    )
}

fn forbids_argument_naming(
    entry: &str,
    parameter: &str,
    receiver: &Dtype,
    argument: &Dtype,
    named: &dyn Fn(&Dtype) -> String,
) -> Option<(Rule, String)> {
    if matches!(entry, "Expr.list.get" | "Expr.arr.get")
        && parameter == "index"
        && matches!(argument, Dtype::Struct(_))
    {
        return Some((
            Rule::PlaceIsNotAStruct,
            format!("`index` `{}`", named(argument)),
        ));
    }
    // The kernel of the sets of two lists has no implementation for the inner dtypes `Null` and
    // `Struct`: it panics at execution when the supertype of the inner dtypes of the two lists is
    // one. Beside an `Array` of `Struct` of other fields, Polars errs on some rows and panics on
    // others, as where the array holds nulls alone.
    if is_a_set_of_lists(entry)
        && parameter == "other"
        && let Dtype::List(element) = receiver
        && (elements_of(argument).is_some_and(|second| supertype_has_no_kernel(element, second))
            || matches!(**element, Dtype::Struct(_))
                && matches!(argument, Dtype::Array(second, _) if matches!(**second, Dtype::Struct(_))))
    {
        return Some((
            Rule::ElementDtypeIsImplemented,
            format!("`other` `{}`", named(argument)),
        ));
    }
    // The angle of a point is asked of the two values it is given: the first stands as the receiver
    // and the second as the argument, and the first alone is judged beside one of its own dtype.
    // The clause names the parameter that is given the `Struct`: the first, `y`, stands as the
    // receiver.
    if entry == "polars.arctan2"
        && matches!(parameter, "y" | "x")
        && let Some((given, struct_)) = [("y", receiver), (parameter, argument)]
            .into_iter()
            .find(|(_, dtype)| matches!(dtype, Dtype::Struct(_)))
    {
        return Some((
            Rule::AngleIsNotOfAStruct,
            format!("`{given}` `{}`", named(struct_)),
        ));
    }
    // Polars reads `bins` as a column of floats and panics on a string it cannot read and on a
    // `Struct`.
    if entry == "Expr.hist"
        && parameter == "bins"
        && matches!(argument, Dtype::String | Dtype::Struct(_))
    {
        return Some((
            Rule::HistBinsAreNoStringOrStruct,
            format!("`bins` `{}`", named(argument)),
        ));
    }
    // Each bound of `time_ranges` stands alone, so the value it is given is the argument.
    if entry == "polars.time_ranges"
        && matches!(parameter, "start" | "end")
        && matches!(argument, Dtype::Struct(_))
    {
        return Some((
            Rule::TimeRangeBoundIsNoStruct,
            format!("`{parameter}` `{}`", named(argument)),
        ));
    }
    // The form is one the catalogue omits as deprecated, and the clause names the issue that
    // deprecates it, as every refusal of an omitted form does.
    (entry == "Expr.is_in"
        && parameter == "other"
        && nesting_level(receiver) == nesting_level(argument))
    .then(|| {
        let deprecated = crate::omitted_forms()
            .iter()
            .find(|form| form.entry() == entry && form.parameter() == parameter)
            .map_or_else(String::new, |form| {
                format!(", a form deprecated in {}", form.issue())
            });
        (
            Rule::IsInTakesAList,
            format!("`other` `{}`{deprecated}", named(argument)),
        )
    })
}

/// The rule that forbids `entry` the constants and the options it is given, if one does, with the
/// words that say why: `arr.head`, `arr.tail` and `arr.slice` with `as_array=True` are given an
/// offset and a length Polars takes as constants, and `arr.get` is given no index out of bounds of
/// the width of the array, where `null_on_oob` is not set. `width` is that of the array the call
/// follows, where the expression knows it. The tables hold no line for either.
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
                Constant::LiteralWithoutDtype(_) | Constant::Integer(_) => None,
            });
    }
    if entry == "Expr.arr.get" && !set("null_on_oob", "true") {
        let width = i64::try_from(width?).ok()?;
        return constants
            .iter()
            .find_map(|(name, constant)| match constant {
                Constant::LiteralWithoutDtype(index)
                    if *name == "index" && (*index >= width || *index < width.saturating_neg()) =>
                {
                    Some((Rule::ArrayPlaceIsInTheWidth, format!("`index={index}`")))
                }
                _ => None,
            });
    }
    None
}

/// The width of the array that `arr.head`, `arr.tail` or `arr.slice` makes where `as_array` is
/// set, from the constants it is given, as Polars gives it: the first `n` values, the last `n` or
/// the slice from an `offset` of a `length`, each truncated to the width of the array, a negative
/// offset counting from the end of the array. `width` is that of the array it follows. `None`
/// where a value is no constant.
#[must_use]
pub fn width_of_an_array_slice(
    entry: &str,
    constants: &[(&str, Constant)],
    width: usize,
) -> Option<usize> {
    let given = |name: &str, default: i64| match constants.iter().find(|(given, _)| *given == name)
    {
        Some((_, constant)) => constant.integer(),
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

/// Whether `dtype` is or holds, at any depth, a dtype that Polars stores as another dtype: a
/// temporal dtype, `Decimal`, `Categorical`, `Enum`, `Map` or an extension dtype. A column that
/// Polars builds from the stored values alone has the dtype that they are stored as. A dtype that
/// is not known holds none, so that a rule does not refuse what it does not know.
fn holds_a_dtype_stored_as_another(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Date
        | Dtype::Time
        | Dtype::Datetime(..)
        | Dtype::Duration(_)
        | Dtype::Decimal(..)
        | Dtype::Categorical(_)
        | Dtype::Enum(_) => true,
        Dtype::List(inner) | Dtype::Array(inner, _) => holds_a_dtype_stored_as_another(inner),
        Dtype::Struct(fields) => fields
            .iter()
            .any(|field| holds_a_dtype_stored_as_another(field.dtype())),
        // dageist has no variant of these: Polars' own name says which it is.
        Dtype::Unclassified { name, .. } => {
            name == "Map"
                || name == "Extension"
                || is_of_unknown_categories(dtype)
                || class_of_unknown_dtype(dtype)
                    .is_some_and(|class| holds_a_dtype_stored_as_another(&class.example_dtype()))
        }
        _ => false,
    }
}

/// The rule that forbids a value of the dtype `value` to be cast to `target`, if one does: the
/// rows that Polars gives of such a cast are not of `target`, or Polars refuses it. It keeps the
/// values of a `List` or an `Array` cast to a `List` of `Null`, at any depth; it holds the bytes
/// of `Binary` cast to a `List` of `Enum` as `UInt8`; it casts the fields of a `Struct` cast to a
/// dtype other than `String` and keeps the `Struct`; and it casts each field of the `Struct` of a
/// `List` or an `Array` of `Struct` in its place, so it refuses the cast or gives `Struct` values,
/// except where `target` has `String` in the place of the `Struct`, in a `List` or an `Array`. A
/// part of `value` that is not known is not refused. A document names no `Array` and no `Struct`
/// dtype, so `target` is neither where a document gives it.
#[must_use]
pub fn forbids_cast(target: &Dtype, value: &Dtype) -> Option<Rule> {
    fn strings_in_place_of_the_struct(target: &Dtype, value: &Dtype) -> bool {
        let (
            Dtype::List(target) | Dtype::Array(target, _),
            Dtype::List(value) | Dtype::Array(value, _),
        ) = (target, value)
        else {
            return false;
        };
        match value.as_ref() {
            Dtype::Struct(_) => **target == Dtype::String,
            _ => strings_in_place_of_the_struct(target, value),
        }
    }
    fn gives_the_named_dtype(target: &Dtype, value: &Dtype) -> bool {
        match (target, value) {
            (Dtype::List(target), Dtype::List(value) | Dtype::Array(value, _)) => {
                if **target == Dtype::Null {
                    **value == Dtype::Null || **value == unknown_dtype()
                } else {
                    gives_the_named_dtype(target, value)
                }
            }
            (Dtype::List(target), Dtype::Binary) => !matches!(**target, Dtype::Enum(_)),
            (target, Dtype::Struct(_)) => *target == Dtype::String,
            _ => true,
        }
    }
    let value = with_class_examples(value);
    let casts_the_fields =
        inner_struct(&value).is_some() && !strings_in_place_of_the_struct(target, &value);
    (casts_the_fields || !gives_the_named_dtype(target, &value))
        .then_some(Rule::CastGivesTheNamedDtype)
}

/// The rule that forbids `entry`, with `options` chosen, to follow a value of the dtype
/// `receiver`, where Polars would give a value of another dtype than its schema says: a slice of an
/// array with `as_array=True`, or a linear `interpolate` of an array, whose inner dtype is stored
/// as another dtype. The tables hold no line for `as_array` and none for the inner dtypes of an
/// array that `interpolate` follows. The refusal is the rule alone: the dtype at fault is the
/// receiver's, which the case line shows.
#[must_use]
pub fn forbids_receiver_with_options(
    entry: &str,
    options: &[(&str, &str)],
    receiver: &Dtype,
) -> Option<Rule> {
    let Dtype::Array(inner, _) = receiver else {
        return None;
    };
    let given = |name: &str, word: &str| options.iter().any(|(n, w)| *n == name && *w == word);
    let rule = match entry {
        "Expr.arr.head" | "Expr.arr.tail" | "Expr.arr.slice" if given("as_array", "true") => {
            Rule::ArrayCutKeepsItsDtype
        }
        // `linear` is the method where none is given.
        "Expr.interpolate" if !given("method", "nearest") => Rule::ArrayInterpolateKeepsItsDtype,
        _ => return None,
    };
    holds_a_dtype_stored_as_another(inner).then_some(rule)
}

/// The rule that forbids a key that holds an aggregate beside a column, or a
/// column compared with a null, where `context` is a join's own key or the key of a window in
/// what a group by evaluates, if it does. Whether the key holds one is a
/// matter of the whole expression, which the caller found.
#[must_use]
pub fn forbids_non_elementwise_key(context: Context) -> Option<Rule> {
    (context.is_join_key() || context.is_a_group_window_key()).then_some(Rule::KeyIsElementwise)
}

/// The rule that forbids a `Datetime` or a `Duration` made of numeric literals, where
/// `context` is a join's key or inside one, if it does. Whether the call is made of literals alone
/// is a matter of its arguments, which the caller found.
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

/// The rule that forbids an expression to end in `context` with a value of the
/// dtype `result` and the result length `result_length`, if one does.
///
/// `among_others` is how many other predicates stand beside the one the expression is, where it
/// is an item of a list of them.
///
/// `result` is `None` where the dtype is not known: the root function of an expression
/// takes the dtype of a column, and a method that takes an argument gives a dtype
/// the argument decides. An end rule that is about a dtype does not refuse
/// what it does not know; the dtype is known to break it, or the rule is
/// silent.
#[must_use]
pub fn forbids_end(
    context: Context,
    result: Option<&ResultDtype>,
    result_length: ResultLength,
    among_others: usize,
) -> Option<Rule> {
    let known_not_boolean =
        result.is_some_and(|result| result.class() != Some(Representative::Boolean));
    if context == Context::step(Outer::PivotAggregate) && result_length != ResultLength::Scalar {
        return Some(Rule::PivotAggregateGivesOneValue);
    }
    // A predicate of a `having` is one value for each group, which Polars casts to a `Boolean`
    // as it can where it stands alone, so a numeric value is kept and a dtype it cannot cast is
    // not.
    // Beside another predicate it is combined with it as a filter's are, which must be a
    // `Boolean`.
    // The value a condition gives is the predicate where the condition stands as it, so the
    // value of each branch is judged as the predicate is.
    if is_a_having_predicate(context) {
        if context.nested().is_none() && result_length != ResultLength::Scalar {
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

/// Whether some rule says an expression must end `Boolean` in `context`.
pub fn boolean_needed(context: Context) -> bool {
    Rule::ALL
        .into_iter()
        .any(|rule| rule_needs_boolean_end(rule, context))
}

/// Whether the rule says an expression must end `Boolean` in `context`. At most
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
        | Rule::ElementOnlyInABody
        | Rule::FieldStandsInAStructBody
        | Rule::BodyGivesOneColumn
        | Rule::ArrayEvalBodyIsLengthPreserving
        | Rule::AggregatedBodyIsNoConstant
        | Rule::ListFilterPredicateIsBoolean
        | Rule::ColumnInABodyMeetsTheRows
        | Rule::RollingStandsInNoElementBody
        | Rule::ArgSortByNamesItsFirstKey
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
        | Rule::KeyMatchesTheValues
        | Rule::KeyFlagsAreOneForEachKey
        | Rule::UniqueKeysAreNotEmpty
        | Rule::ExcludeFollowsASelection
        | Rule::ExplodeTakesAColumn
        | Rule::ExplodeTakesListsAndArrays
        | Rule::GatherIndicesAreWholeNumbers
        | Rule::UnnestTakesStructs
        | Rule::UnnestFieldsMeetNoColumn
        | Rule::UnpivotNamesMeetNoColumn
        | Rule::UnpivotValuesShareADtype
        | Rule::UpdateColumnsShareADtype
        | Rule::UpdateKeysArePaired
        | Rule::UpdateKeyNamesAreNotRepeated
        | Rule::AsofByColumnIsNotNestedAlone
        | Rule::AsofByColumnsShareADtype
        | Rule::AsofByIsNotEmpty
        | Rule::AsofByNamesArePairedOnce
        | Rule::AsofKeyIsOrdered
        | Rule::AsofKeysArePaired
        | Rule::AsofNearestNeedsADistance
        | Rule::AsofToleranceFitsTheKey
        | Rule::AsofToleranceIsADistance
        | Rule::AsofToleranceIsNotScaled
        | Rule::UniqueKeyIsNotABareValue
        | Rule::FillNullTakesAValueOrAStrategy
        | Rule::FillNullLimitNeedsADirection
        | Rule::FirstSortedColumnIsInTheTable
        | Rule::MatchedColumnCastsToItsDtype
        | Rule::SchemaColumnsAreInTheTable
        | Rule::TableColumnsAreInTheSchema
        | Rule::ShiftFillMeetsTheShiftedDtype
        | Rule::CategoriesAreTheSame
        | Rule::EnumLiteralIsACategory
        | Rule::EnumFillTakesNoStringLiteral
        | Rule::KeptOrderNeedsKeysOfTheRows
        | Rule::LiteralBesideValuesInAGroup
        | Rule::LookupListIsTyped
        | Rule::StructKeyIsNotFilledWithANumber
        | Rule::StructIsNoBoundOfALiteral
        | Rule::MomentIsNotShiftedInAnOpenNumber
        | Rule::BoundNeedsADtype
        | Rule::OpenNumberFloorDivisorBecomesNumeric
        | Rule::ReinterpretTakesSignedOrADtype
        | Rule::OpenNumberIsNotReinterpreted
        | Rule::AngleIsNotOfAStruct
        | Rule::AppendWithoutUpcastMeetsOneDtype
        | Rule::ConcatArrMeetsOneDtype
        | Rule::ConcatCastsToTheSupertype
        | Rule::ConcatDecimalsAreOneDtype
        | Rule::ConcatTakesNoStrict
        | Rule::AlignSharedColumnsAreKeys
        | Rule::AlignTakesACommonColumn
        | Rule::DateDiffTakesDatesOrTimes
        | Rule::ArrayWidthIsALiteral
        | Rule::TimeRangeBoundIsNoStruct
        | Rule::FormatPlacesAreTheArguments
        | Rule::FlatNumberIsNoList
        | Rule::OverlappingIsNotLeftmost
        | Rule::ReplacementListMeetsThePatterns
        | Rule::ReplacementListsHoldNoNull
        | Rule::DurationIsValid
        | Rule::ElementDtypeIsImplemented
        | Rule::ElementDtypeIsMeasured
        | Rule::CastGivesTheNamedDtype
        | Rule::DtypeOfEachValueIsRead
        | Rule::NestedStructsShareFields
        | Rule::ArrayCutIsOfAConstant
        | Rule::ArrayPlaceIsInTheWidth
        | Rule::ArrayCutKeepsItsDtype
        | Rule::ArrayInterpolateKeepsItsDtype
        | Rule::PlaceIsNotAStruct
        | Rule::ArraysMeetAtOneWidth
        | Rule::PatternIsValid
        | Rule::PathIsNotEmpty
        | Rule::PathIsNotAUrl
        | Rule::PathDoesNotBeginWithATilde
        | Rule::PathHasNoParentPart
        | Rule::RelativePathHasPlainParts
        | Rule::RelativePathNeedsAWorkspace
        | Rule::CsvByteIsOneByte
        | Rule::QuoteCharDiffers
        | Rule::CommentPrefixIsNotEmpty
        | Rule::InferSchemaLengthIsBounded
        | Rule::InferSchemaLengthIsPositive
        | Rule::NewColumnsAreNamedOnce
        | Rule::NewColumnsBesideSchemaNeedAHeader
        | Rule::SchemaOverridesStandWithoutSchema
        | Rule::IgnoredExtraColumnsAreTruncated
        | Rule::ReaderReadsTheDtype
        | Rule::RowCountIsUnsigned
        | Rule::RowIndexOffsetFitsTheIndex
        | Rule::SchemaColumnsAreNamedOnce
        | Rule::RowIndexNameIsNoSchemaColumn
        | Rule::RowIndexNameIsNoLineColumn
        | Rule::CompressionLevelFitsTheCompression
        | Rule::SizeInRowsFitsTheIndex
        | Rule::DataPageSizeIsUnsigned
        | Rule::MetadataKeysAreNamedOnce
        | Rule::MetadataKeepsArrowSchema
        | Rule::ParquetStructHasAField
        | Rule::JsonLinesHoldNoBinary
        | Rule::CsvByteStandsApartFromValues
        | Rule::CsvColumnDtypeIsWritten
        | Rule::ExternalCompressionLevelFitsTheCompression
        | Rule::CsvTableHasAColumn
        | Rule::CsvWriterByteIsOneByte
        | Rule::CsvWriterQuoteCharDiffers
        | Rule::CumulativeEvalBodyIsScalar
        | Rule::CumulativeEvalBodyKeepsItsDtype
        | Rule::CumulativeEvalBodyReadsNoColumnInAGroup
        | Rule::CumulativeEvalFollowsNoScalarInAGroup
        | Rule::FieldStandsInNoElementBody
        | Rule::StructBodyFollowsNoFieldOfOneValueInAGroup
        | Rule::StructBodyKeepsItsDtypeOverNoGroup
        | Rule::StructOfOneValueTakesOperatorsInAGroup
        | Rule::StructBodyMeetsTheRows
        | Rule::LiteralStructInAGroupTakesLiterals
        | Rule::CumulativeEvalMinSamplesIsUnsigned
        | Rule::CumulativeEvalWindowReadsNoColumn
        | Rule::ExtensionFitsTheCompression
        | Rule::FloatPrecisionFits
        | Rule::LineTerminatorEndsARow
        | Rule::NullValueNeedsNoQuotes
        | Rule::ScientificDecimalCommaNeedsAPrecision
        | Rule::TemporalFormatNeedsNoQuotes
        | Rule::RangeIsValid
        | Rule::ReplacementValuesMatchInNumber
        | Rule::ReshapeDimensionsAreValid
        | Rule::DecimalScaleIsInRange
        | Rule::EwmDecayIsValid
        | Rule::HistBinsAreNoStringOrStruct
        | Rule::HistBinsIncrease
        | Rule::HistTakesBinsOrABinCount
        | Rule::HolidaysAreAListOfDates
        | Rule::IntegerBaseIsInRange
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
        | Rule::JoinWherePredicateIsElementwise
        | Rule::JoinWherePredicateIsNoSelection
        | Rule::JoinWhereTakesAPredicate
        | Rule::JsonEncodeTakesNoBinary
        | Rule::JsonPathIsValid
        | Rule::FieldIndexIsInTheStruct
        | Rule::FieldIsOfTheStruct
        | Rule::FieldNamesFitTheStruct
        | Rule::GroupedNamesAreDistinct
        | Rule::IsInTakesAList
        | Rule::ItemTakesOneValue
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
        | Rule::VerticalConcatColumnsMatch
        | Rule::WeekMaskHasABusinessDay
        | Rule::WeekMaskIsSevenFlags
        | Rule::WindowInputIsNotCounted
        | Rule::WindowInputIsNotWidened
        | Rule::WindowIndexIsAColumn
        | Rule::WindowIndexIsADateOrInteger
        | Rule::WindowKeyGivesEachRowAValue
        | Rule::WeekdayStartNeedsADate
        | Rule::WrittenNamesAreDistinct
        | Rule::BinArgumentIsValid
        | Rule::BinBreaksAreValid
        | Rule::BinCountIsWithinBounds
        | Rule::BinCountTakesNumeric
        | Rule::BinLabelsAreOneForEachBin
        | Rule::CatMethodTakesCategories
        | Rule::CatToTakesCategories
        | Rule::CatToTakesCodes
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
/// words, or `None` where it fits the call: a `{}` placeholder for each expression and no other
/// placeholder, a brace written as itself being doubled. Polars refuses a placeholder that has no
/// expression, an expression that has no placeholder and an unmatched brace when it builds the
/// call. A placeholder with anything between its braces is not offered: Polars parses and executes
/// one that holds an integer, a name or a format specification, as `{0}`, `{name}` and `{:.2f}`,
/// and refuses one that holds another string, as `{ }` and `{a b}`, which the words say alike.
#[must_use]
pub fn format_refusal(template: &str, arguments: usize) -> Option<String> {
    let mut placeholders = 0_usize;
    let mut characters = template.chars().peekable();
    while let Some(character) = characters.next() {
        match (character, characters.peek()) {
            ('{', Some('{')) | ('}', Some('}')) => {
                characters.next();
            }
            ('{', Some('}')) => {
                characters.next();
                placeholders += 1;
            }
            ('{', _) => {
                return Some(if characters.any(|later| later == '}') {
                    "a placeholder other than `{}`".to_owned()
                } else {
                    "a `{` opens a placeholder that is never closed".to_owned()
                });
            }
            ('}', _) => {
                return Some("a `}` closes a placeholder that is never opened".to_owned());
            }
            _ => {}
        }
    }
    (placeholders != arguments).then(|| {
        format!(
            "`f_string` has {placeholders} `{{}}` placeholders and `args` has {arguments} expressions"
        )
    })
}

/// Whether Polars casts a value of the dtype `result` to a `Boolean`, as a `having` does to keep a
/// group or not: a `Boolean`, a numeric value, or null. A dtype with no class is not one of them.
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
