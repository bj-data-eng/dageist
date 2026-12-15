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
            "a pivot's aggregate must give one value for each group"
        }
        Rule::ConditionPredicateIsBoolean => "a condition's predicate must be Boolean",
        Rule::ArrayCutIsOfAConstant => {
            "the offset and the length of the first values, the last values and a part of an array cut as an array, with `as_array` set, are constant whole numbers: Polars reads them from the expressions as they are typed, refuses a column, a number with a fraction typed in without a whole number dtype, a text or a null when it builds the expression, saying that the offset or the length must be a constant whole number, and panics where one is a calculation, a sum or a product of numbers typed in, or a difference past the whole numbers"
        }
        Rule::ArrayPlaceIsInTheWidth => {
            "a place typed in as a whole number that `get` reads of each array lies within the width of the array unless `null_on_oob` is set: Polars refuses a place beyond it, as `get(3)` and `get(-4)` of arrays of three are, where it reads the schema"
        }
        Rule::ArrayCutKeepsItsDtype => {
            "the first values, the last values and a part of an array of moments, dates, times, lengths of time or decimals are not cut as an array, with `as_array` set: Polars gives the schema of the array it makes the dtype of its elements, and the rows of it the whole numbers they are stored as"
        }
        Rule::PlaceIsNotAStruct => {
            "the place that `get` reads of each list or array is a whole number, or what Polars casts to one, and not a struct: Polars panics on one where the rows run, unwrapping the cast that failed"
        }
        Rule::ArraysMeetAtOneWidth => {
            "arrays that meet, as the operands of a method or the values of a condition, and give an array, or that one is looked up in, or that `list.concat` joins into a list, or `arr.dot` multiplies by their positions, must be of one width, which must be known: Polars refuses to add arrays of two widths or to look one up in the other, and `arr.dot` of two widths when it works out the schema, whatever the rows, in both its engines; it refuses `list.concat` of two widths only where the rows run, in both its engines, and takes it on a table with none, which the rule refuses all the same (an array of nothing but nulls that `list.concat` is given as an operand is free of the width, and the one it follows is not); it gives a list where it fills one with the other or takes one for a value of a condition and the other for another"
        }
        Rule::ElementDtypeIsMeasured => {
            "a method whose answer depends on the element dtype of a list or an array must be given one the tables measure it on, the whole numbers, the floats, text, booleans, dates and datetimes: Polars is not asked of another, which it may panic on"
        }
        Rule::ElementOnlyInPivotAggregate => "`polars.element` stands only in a pivot's aggregate",
        Rule::EwmDecayIsValid => {
            "an exponentially weighted method over the rows is given exactly one of `com`, `span`, `half_life` and `alpha`, in its range: `com` of nothing or more, `span` of one or more, `half_life` above nothing and `alpha` above nothing and at most one: Python refuses none given, more than one and a number outside its range before Polars is asked, whatever the values, and turns the one given into the smoothing factor Polars is asked with"
        }
        Rule::EwmKeyMatchesTheValues => {
            "the key an exponentially weighted method of a length of time follows must be given as many values as the values the method follows: Polars refuses a key of one value beside many values, of many beside one, and of none beside any, as of another length, in both its engines, on a table with rows or none, and takes a key of a count the values have; a key whose count of values that the data or the arguments decide is not known to be theirs is refused too"
        }
        Rule::FieldIsOfTheStruct => {
            "a field that a method reads or drops must be one of the fields of the struct it follows: Polars refuses a name that is none, as one that was renamed or dropped before is"
        }
        Rule::FieldNamesFitTheStruct => {
            "the names given to the fields of a struct must be as many as its fields where it is renamed, or as the places of the array it is made of, and no two fields of a struct may be named alike: Polars refuses names of another number and two fields of one name"
        }
        Rule::OneColumnIsNeeded => {
            "a filter's only predicate must be one column: an expression that gives several, as the unnest of a struct of several fields does, is ambiguous, and one that gives none, as the unnest of a struct of no field does, is empty, and Polars refuses both; beside another predicate each expression it expands to is a predicate of its own, which it takes"
        }
        Rule::WrittenNamesAreDistinct => {
            "the columns that the items of a select or of with_columns write must be named differently: an unnest and a field read write the names of the fields, and Polars refuses two items that write one name"
        }
        Rule::AliasIsNoJoinKey => {
            "`alias` may not stand in a join's key, nor may `row_index`, `ones` and `zeros`, which Python makes with an alias: Polars refuses it wherever it stands in the key, whatever the rows, and says of an `alias` \"'alias' is not allowed in a join key, use 'with_columns' first\"; add the column in a step before the join, or name a column the key reads with a method of `name`, which a key may hold"
        }
        Rule::NameKeepNeedsAColumn => {
            "`name.keep` keeps the name of the first column an expression reads, and Polars refuses an expression that reads none, one made of numbers or text typed in, the count of the rows or a range of typed numbers, with \"`name.keep_name` expected at least one column name\", whatever the rows: read a column in it, or name it with `alias`"
        }
        Rule::ColumnPlaceIsInTheTable => {
            "a column read by its place is one the table holds: `first` and `last` need a column, and `nth` is given places from minus the number of columns to one less than that number, unless `strict` is false, which leaves out the places the table does not hold; Polars refuses any other, with \"cannot get the n-th column when schema has m columns\", whatever the rows"
        }
        Rule::OneOrZeroFitsTheDtype => {
            "`ones` and `zeros` are given the dtype of a whole number, a float, `Boolean`, text, a decimal that holds the value, or a list or an array of them: Python has no one or zero for a date, a moment, a time of day, a length of time, `Null`, `Binary`, `Categorical`, `Enum` or a struct, and refuses it with \"invalid dtype\" before it asks Polars, whatever the rows; a list or an array of a dtype that has none is taken by Python, which fills it with nulls"
        }
        Rule::PivotAggregateReadsNoColumn => {
            "a pivot's aggregate reads the values it aggregates with `element()` and no column, by its name or by its place: Polars takes `first()` and `nth(0)`, `strict` set or not, there as it takes `element()`, and refuses every other form of `first`, `last` and `nth`, a name given to `first` or `last`, `last()`, and `nth` of another place, of several places or of none among them, whatever the rows; read the values with `element()`"
        }
        Rule::FilterPredicateIsBoolean => "a filter's predicate must be Boolean",
        Rule::FlatNumberIsNoList => {
            "a number typed without a dtype is not given as the places `list.gather` takes, as the other array of `arr.dot`, or beside an array that `list.concat` joins it to: Polars refuses `list.gather` and `arr.dot` of it when it works out the schema, as a flat value where a list of whole numbers or an array is wanted (`indices must be a list of integers, not a flat dyn int`, `arr.dot expects Array inputs, got dyn int`), and `list.concat` of it when the step runs, as a value that has no supertype with the array, even on a table with no rows, for it works out the schema as a list of an unknown dtype, all of them whatever the values and in both its engines; type it in as a list, or as an array with `to_array`, or take the column"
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
        Rule::FoldedFunctionIsNoJoinKey => {
            "a moment or a length of time made of numbers typed in is folded by Polars into a literal named by an alias, which a join's key may not hold: give it a column among its parts, or make it in a step before the join"
        }
        Rule::GroupWindowReadsTheTable => {
            "a window may not stand in the keys or the aggregates of a group by whose keys and aggregates read no column of the table, where one key is not one value: Polars' streaming engine plans such a group by from a table it has pruned to no column, and sizes the rows of a window from nothing; where the window is in an aggregate or in the condition of `having` and the keys make more groups than the table has rows it reads past what it holds and its process ends with a segmentation fault, and where a key is the window, the keys it gives are the value of the window once and the memory that held nothing for the rest (Python Polars 2.2.0); the engine asks Polars' own analysis of each key, condition and aggregate against the table the step reads, as the group by is built, whether it reads a column and whether a key is one value; give an aggregate of a column beside the window, or a key that reads a column, or make the values in a step before the group by"
        }
        Rule::GroupKeysDependOnTheTable => {
            "a group by that goes on to count its groups needs a key that depends on the table, or keys that are one value each: where no key depends on the table, as a column, a selection of columns, the length of the table, a window over its rows, a rolling window and the field of a struct do, and one is not one value, as a range, a repeat, a linear space, a connected list, a literal's head, the value counts of a literal that are unnested or what is made of them value by value are not, Polars' streaming engine plans the groups by sizing them from a column of the table, and where every aggregate reads none either, as `len` does, the table has been pruned to no column and the plan panics on `input_schema.get_at_index(0).unwrap()` (`crates/polars-stream/src/physical_plan/lower_group_by.rs:1244`, Python Polars 2.2.0); the engine asks Polars' own analysis of each key against the table the step reads, as the group by is built, whether it depends on the table and whether it is one value, and a key Polars cannot resolve is not one value; a key that depends on the table, as a column does, or is one value, as a literal, an aggregate of values or a condition of literals is, and an aggregate of a column, of a literal, or none at all, give it a plan that works, where no key is a window, which `group-window-reads-the-table` refuses; give a key that reads a column, or make the values in a step before the group by"
        }
        Rule::GroupedNamesAreDistinct => {
            "the columns a group by gives must be named differently: a key is named by the column it reads or the name it is given, an aggregate by the column its chain reads or the name it is given, and Polars refuses two that are named alike, as a key and an aggregate of the same column are"
        }
        Rule::HavingGivesOneValue => {
            "a having's predicate must give one value for each group: the values of the group, as a column or a method that keeps some of them gives, are a list that Polars cannot cast to a Boolean when it runs the rows, so give an aggregate such as the sum, the first value, whether all are true, or a count compared with a number"
        }
        Rule::HavingCastsToBoolean => {
            "a having's predicate must be a value Polars casts to a Boolean to keep a group or not: a Boolean, a number, or null where it stands alone, and not text, a date, a list or a struct, which it refuses when it runs the rows; beside another predicate, which Polars combines it with as the predicates of a filter are, it must be a Boolean"
        }
        Rule::HolidaysAreAListOfDates => {
            "the holidays a business-day call is given are a list of dates, an expression of the dtype `List(Date)`: Polars refuses an expression of any other dtype when it works out the schema, with `dtype of holidays list must be List(Date)`, whatever the rows, in both its engines, on a table with rows or none, and whatever the receiver is: a number typed without a dtype, a null, a date or a moment, a list of numbers, of texts, of moments or of lists, an array and a struct, and a list typed in without elements, which is a list of nulls; a list of dates typed in, a column of lists of dates and a null given the dtype of a list of dates are read, and the rows may still refuse a null among the dates"
        }
        Rule::IsInTakesAList => {
            "is_in must be given a list or an array to look the value up in, or a collection imploded, and not a collection nested as deeply as the value it follows, as a column of its own dtype is: Polars deprecates that form as ambiguous (pola-rs/polars#22149) and panics on one value looked up in another, so give a list, or the collection imploded"
        }
        Rule::JoinKeyNamesAreNotRepeated => {
            "a join may not pair the same two output column names twice: where two keys on one side are named alike, the keys they are paired with must be named differently"
        }
        Rule::KeptOrderNeedsKeysOfTheRows => {
            "where `maintain_order` keeps the order of the groups, a key must give one value or as many as the table has rows: Polars refuses a key that takes some of the values, as head, filter and drop_nulls do, for lengths that differ where the arguments or the data make it fewer, so give the key as a column, or leave the order unset"
        }
        Rule::KeyFlagsAreOneForEachKey => {
            "the flags a call takes for each key, `reverse` of `top_k_by`, `bottom_k_by` and the steps `top_k` and `bottom_k`, and `descending` and `nulls_last` of `arg_sort_by`, `sort_by` and the step `sort`, are one flag, which is the flag of every key, or a list with one flag for each key, each true or false: Python refuses a list of another length with `the length of `reverse` (1) does not match the length of `by` (2)`, and a flag of the list that is not set with `'None' is not an instance of 'bool'`, before it asks Polars, whatever the rows, in both its engines, on a table with rows or none"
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
        Rule::ReinterpretTakesSignedOrADtype => {
            "`reinterpret` is given `signed` or a `dtype`, and not both and not neither: Python refuses both and neither with `reinterpret requires exactly one of `signed` or `dtype` to be specified` before it asks Polars, whatever the rows, in both its engines, on a table with rows or none; a `signed` written as none is not given, so `signed=None` beside a `dtype` is a call of the `dtype` alone"
        }
        Rule::OpenNumberIsNotReinterpreted => {
            "`reinterpret` may not follow a number typed without a dtype, or one that the calls that keep it open make of it: Polars keeps such a number in a dtype that is open, and refuses it with a `dtype` when it plans the step and with `signed` where it evaluates the rows, in both its engines; give the number a dtype, as `pl.lit(1, dtype=pl.Int64)` does, cast it, or reinterpret a column or an aggregate"
        }
        Rule::ShiftFillMeetsTheShiftedDtype => {
            "the dtype shifted and the dtype of the fill have none in common: a list, an array, a struct, a binary, a categorical or an enum is not shifted with a number written without a dtype; a binary, a categorical or an enum is shifted with no fill, a text, a null of the dtype Null or a value of its own dtype, and not with a number, a flag, a decimal, a date, a time of day, a moment, a length of time, a list, an array or a struct, written in or given a dtype, nor a null of such a dtype; and a value of a binary, a categorical or an enum fills no column but a text, a column of the dtype Null and one of its own dtype. Polars' development branch refuses all of these when it plans the shift, with `failed to determine supertype` or `got invalid or ambiguous dtypes`, except a struct shifted with a number written without a dtype, which it plans as the dtype of the number, an upcast it marks to raise an error in 3.0; Polars 2.2.0 does not refuse any of them when it plans the shift, and when it runs it refuses some, panics on some and gives a column for others; a list, an array or a struct shifted with a value of a class of the tables is left to the tables, which refuse a text as the fill of a list or an array, as Polars does; fill the column with a value of its own dtype, or leave the fill out"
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
        Rule::KeyIsElementwise => {
            "a join's key, and the key of a window in what a group by evaluates in `agg` or `having`, must be elementwise: an aggregate may not stand in it beside a column (`lower_bound` and `upper_bound` are none, as Polars plans each as a literal and drops what it follows), nor a method that takes some of the values, as head and filter do, or gives the elements of what it follows, as explode and list.explode do, unless it goes on to an aggregate, nor a column be compared with a null, nor a column of whole numbers be compared for missing values with a literal that is a number with a fraction or a whole number its dtype cannot hold, as Polars reads the literal (a literal of 16 bit floats or of Boolean, and a float that does not cast exactly, are kept), nor a replacement take a value that reads a column"
        }
        Rule::LiteralBesideValuesInAGroup => {
            "in `agg`, in `having` and in a pivot's aggregate, a literal that dt.replace, str.splitn or str.split_exact maps may not be given the values of the group beside it (in a `having` only where it stands beside another value), nor one value that an aggregate gave in a `having`, a literal that sort_by sorts by them may not stand alone, and a literal that replace, replace_strict, str.replace or str.replace_all replaces may not be given either: Polars cannot replace a literal by values for each row, and refuses the map of one value beside many as of another length"
        }
        Rule::LookupListIsTyped => {
            "a value made of literals alone, or that reads a whole number other than an Int32, may not be looked up with is_in in a list gathered from numbers typed without a dtype, as a repeat of one is, or what the calls that keep it open make of it, nor in what the calls that keep a list make of such a list: Polars makes the set to look in as a series of the open dtype, which it cannot make, and panics, for a value of literals; the open numbers fall back to an Int32, which a whole number of another dtype is refused beside, or panics beside where a group by or a window runs it in memory, so give the numbers a dtype, or cast the column to an Int32"
        }
        Rule::SampleTakesNOrAFraction => {
            "`sample` is given `n` or a `fraction`, and not both: Python refuses both with `cannot specify both `n` and `fraction`` before it asks Polars, whatever the values, the receiver, the table and the engine, on a table with rows or none, even where both are 0, in the method of an expression and in the method of a list alike; a call given neither takes one value, as `n` is 1 unless it is given; and a null typed in is given, as it is no `None` of Python's"
        }
        Rule::SeedIsUnsigned => {
            "the seed of `hash`, `rank`, `rolling_rank`, `rolling_rank_by`, `sample`, `list.sample` and `shuffle`, where it is typed in, is a whole number from nothing: Python passes it to Polars as an unsigned whole number of 64 bits and refuses a seed below nothing before it asks Polars, whatever the values, the method of a rank and the engine, on a table with rows or none"
        }
        Rule::JsonPathIsValid => {
            "a JSON path typed in must be one Polars can compile, as `$.a` and `$[0]` are and `a`, an empty text and `$.` are not: Polars compiles the path before it reads a row and refuses one it cannot, whatever the values, on a table with rows or none, in both its engines; a text that is no JSON, or holds nothing at a path that compiles, gives a null where the rows are read"
        }
        Rule::BoundNeedsADtype => {
            "`lower_bound` and `upper_bound` may not be asked of a number typed without a dtype, or one that the calls that keep it open make of it: Polars cannot say the bound of the open dtype it keeps such a number as, and refuses it when it plans the step, whatever the values, in both its engines, on a table with rows or none; give the number a dtype, as `pl.lit(1, dtype=pl.Int64)` does, or ask a column"
        }
        Rule::OpenNumberIsNotFloorDividedByANull => {
            "a number typed without a dtype, or one that the calls that keep it open make of it, may not be divided by a null typed without a dtype with `floordiv` or `truncdiv`, given the dtype Null or made of such nulls: Polars divides it through a kernel that borrows the null as a series of the dtype the open number falls back to, and panics where it is none, in both its engines; divide a number of a dtype of its own, a column or an aggregate, or give the null a dtype"
        }
        Rule::MomentIsNotShiftedInAnOpenNumber => {
            "a date, a moment, a length of time or a time of day may not be shifted with a fill that is a number typed without a dtype, or one that the calls that keep it open make of it: Polars plans the shift as the dtype of what it shifts and builds the fill as another, and its streaming engine panics where it reads the values it built, in some places and not in others, so the fill is required to have a dtype wherever the shift stands; give the fill a dtype, as `pl.lit(1, dtype=pl.Int64)` does, or leave the fill out"
        }
        Rule::StructIsNoBoundOfALiteral => {
            "a struct may not be the bound of the clip of a literal: Polars reads the struct as the bound of the number it clips through a kernel that borrows the number's series from it, and panics, in both its engines, where the literal is a number, and refuses the clip of a text, a flag or a null; clip a field of the struct, or clip a column"
        }
        Rule::StructKeyIsNotFilledWithANumber => {
            "a struct may not be filled with a number typed without a dtype, or one that the calls that keep it open make of it, where it is a key of a group by: Polars fills it with a struct of the number, and its streaming engine panics where the filled struct is a key of the groups, or refuses the cast of the number to a text field of the struct; fill the struct with a struct, or fill its fields"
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
        Rule::AngleIsNotOfAStruct => {
            "the angle of a point, `arctan2`, is not asked of a struct, as the `y` or as the `x`: Polars reads the `y` as numbers and overflows its stack where a row of a struct holds a value, which ends the process in both its engines, whatever the fields, and panics where it unwraps the cast of a struct given as the `x`, in both its engines; a table with no row, and a struct that is null in every row, give nothing, which the rule refuses as well. Take the angle of a field of the struct, or of a column"
        }
        Rule::ConcatArrMeetsOneDtype => {
            "the expressions that `concat_arr` gathers into an array are of one dtype, to the unit, the zone and the precision they are counted in: Polars refuses moments or lengths of time in two units, decimals of two precisions and a number typed without a dtype beside any other, where it reads their dtypes before it reads a row, in both its engines, whatever the values, on a table with rows or none; arrays of different widths are gathered into one as wide as all of them together, and the dtypes that differ by more than that are the ones the tables say it refuses"
        }
        Rule::FormatPlacesAreTheArguments => {
            "the template `format` writes holds one `{}` place for each expression it is given, writes a brace as itself by doubling it, and holds no other place: Polars refuses a place for which no expression is given, an expression for which there is no place, and a brace that opens or closes nothing, when the call is built, in both its engines, whatever the values, on a table with rows or none, and the numbered, named and specified places that it also reads are not offered"
        }
        Rule::AppendWithoutUpcastMeetsOneDtype => {
            "an append that is told not to upcast, `upcast` set to false, is given the dtype of the values it follows: Polars joins two columns of one dtype and refuses two that differ, as a whole number beside a float, a moment in a unit beside another, or a number typed in without a dtype beside any, in both its engines, whatever the values; leave `upcast` at true, which meets the two in the dtype that holds both"
        }
        Rule::ElementDtypeIsImplemented => {
            "a method of lists and arrays must be given an element dtype that Polars implements it for: it panics for the others where the rows run, on a thread of its own that its streaming executor may not recover from"
        }
        Rule::TimeZoneIsValid => {
            "a time zone must be one Polars reads: a name of the time zone database or a fixed offset, and not, for the moment a method of text reads by a format that holds no offset, the selector `*`, which stands for every zone in a dtype and is no zone a moment is made in. Where the format is given, Polars refuses it, in both its engines, whatever the text, on a table with rows or none. Where it infers the format it refuses it as soon as it reads a row, but for a call that is not strict, whose moments are all null: in both engines for `earliest` and `latest` and in the in-memory engine for `raise` and `null`, whose streaming engine refuses them, and for a table with no rows, which both give an empty column. The walk refuses it there too, as a moment of no zone gives nothing a later step can read"
        }
        Rule::TypedListIsGivenAListDtype => {
            "a list typed in is given the dtype of a list, or of nothing: Python builds it as the one value of a series of that dtype and refuses the dtype of one value, such as a whole number or a text, before it asks Polars, whatever the elements, in both its engines, on a table with rows or none"
        }
        Rule::TypedListElementsFitTheirDtype => {
            "the elements of a list typed in, given the dtype of a list, are each of a kind that dtype reads: Python's constructor refuses a number with a fraction given to whole numbers, a text given to numbers or to flags, a whole number or a flag given to text, and a text beside whole numbers or flags given to a date, a moment or a time of day, whatever the value, in both its engines, on a table with rows or none; a value of a kind it reads, one too wide for it or a text that is no moment, is for the value to say; and a text given to a length of time is refused although Python reads it as a null, silently, which makes the rule stricter than Python there"
        }
        Rule::TypedListMeetsOneDtype => {
            "the elements of a list typed in without a dtype are read as one dtype: Python types the list by its first element that is not null, reads a whole number or a flag after a number with a fraction, a flag after a whole number, and refuses any other later element, a text beside numbers or flags, and any element of another kind beside a null, whatever the values, in both its engines, on a table with rows or none; a list of nothing, or of nulls, is a list of nulls"
        }
        Rule::ToStructNamesAreDistinct => {
            "no two names given to the fields of a struct that a list or an array is made may be alike: Polars 2.2.0 accepts them and builds a struct that disagrees with itself, as its dtype and its series hold two fields of one name, and refuses the same names for a struct made of columns or renamed"
        }
        Rule::StructArithmeticNeedsNumbers => {
            "arithmetic with a struct needs its fields to be numbers: Polars refuses the absolute value, the negation, the sign, a clip and a power of a struct whatever its fields are, the sum, the difference, the product and the quotients of one that has a field of text, a date, a moment or a time, and every operator of a struct and a list, whatever the fields and the values"
        }
        Rule::StructIsFilledForwardOrBackward => {
            "a struct is filled by a strategy only forward or backward: Polars refuses the smallest, the largest, the mean, zero and one where the struct holds a null, which a pivot's missing cells make, and does nothing where it holds none"
        }
        Rule::ValuesMeetInCount => {
            "the values a call meets must be one value, which meets each of the others, or as many as one another: a count of values that the data or the arguments decide, as the first values of a column or the values that differ are, is not the table's rows and not another count it is not known to equal, and a replacement's new values and default are not a count of more than one value beside the one value they are met by: Polars' in-memory engine broadcasts the one value to them and not they to it, and refuses them as of another length, where its streaming engine, which a step runs on, runs a default of the rows beside one value, which the rule refuses for both"
        }
        Rule::WeekMaskIsSevenFlags => {
            "a week mask is seven flags, Monday first, each true or false: Python reads a sequence of booleans of that length and refuses another length, with `expected a sequence of length 7`, and a flag that is unset, with `'None' is not an instance of 'bool'`, before it asks Polars, whatever the dates, in both its engines, on a table with rows or none"
        }
        Rule::WeekMaskHasABusinessDay => {
            "a week mask has a day that counts: Polars refuses a mask of seven days that are all off when it collects the rows, not when it works out the schema, with \"`week_mask` must have at least one business day\", whatever the dates, in both its engines, on a table with rows or none"
        }
        Rule::WindowInputIsNotCounted => {
            "a window takes a value as long as its group, and a count of values that the data or the arguments decide is not, nor is the one value that a method took of one value, unless the window joins the values of a group into a list or explodes them; and a call that ranks the rows of the group by the one value that a method took of one value is refused whatever the window joins, for the ranking needs a key as long as the group"
        }
        Rule::WindowInputIsNotWidened => {
            "a window takes a value as long as its input, and a value of one row that a part widens, as dt.replace's parts do, is not: Polars refuses the length of its output"
        }
        Rule::MomentsShareAZone => {
            "moments that are compared, subtracted, filled, bound by one another, met by the least, the greatest, the sum, the mean or the first that is not null of several expressions, gathered into a list or an array, the two expressions of a rolling correlation or covariance, or given as the values of a condition or as a replacement's new values and default, must be in one time zone: Polars finds no dtype that two zones have in common, and fails where a shift is filled with a moment of another zone"
        }
        Rule::ParameterTakesOneValue => {
            "a parameter that Polars reads as one value must be given one: not the rows, nor a count of values that the data or the arguments decide, and, for the count of rows that `shift` and `diff` look back by and the value `shift` fills with, not the one value that a method took of one value either, which Polars cannot tell is one before the rows run"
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
        Rule::RangeIsValid => {
            "a range or a repeat typed in must be one Polars can make and cut: a step other than nothing, an interval above nothing that its bounds are read in, bounds the dtype holds, a number of values that is not below nothing, and, of it, no length below nothing to cut any value by; and the number of values that `extend_constant` adds, typed in, must be read as a whole number from 0 to 2^64 less 1: a whole number from nothing up, a float above minus one and below 2^64, which is cut toward nothing, or a text of digits of such a whole number, and no null, no number of minus one or less or of 2^64 or more and no other text: Polars casts it to an unsigned whole number of 64 bits, refuses it in its in-memory engine and panics on it in its streaming engine, whatever the values are"
        }
        Rule::ReplacementValuesMatchInNumber => {
            "a replacement takes as many new values as old ones, or one, and a strict one a default of as many values as what it follows, or one"
        }
        Rule::RollingMinSamplesFitsTheWindow => {
            "the samples a rolling window needs to give a value may be no more than the window holds: Polars refuses a `min_samples` above the `window_size` of the sum, the smallest, the largest, the mean, the median, the standard deviation, the variance, a quantile and a rank of a window of a count of values, and the correlation and the covariance of two such windows, whatever the values, in its in-memory engine, and in its streaming engine where the values the window follows hold any, as one value or the rows of a table with rows do; where they hold none, as on a table with no rows or after a condition that keeps no row, its streaming engine gives nothing; the skew and the kurtosis give nothing for it and are not refused"
        }
        Rule::RollingValuesAreNotAStruct => {
            "the mean, the median, a quantile, the standard deviation and the variance of the values in a window may not be asked of a struct: Polars casts the struct to numbers field by field, and panics where it reads the rows, whatever the window, the key and the fields, in both its engines; take the statistic of a field of the struct"
        }
        Rule::RollingKeyMatchesTheValues => {
            "the key a rolling window of a length of time follows must be given as many values as the values the window follows: where the values the window follows hold any, Polars refuses a key of one value beside many values, of many beside one, and of none beside any, as of another length, in both its engines, on a table with rows or none; where they hold none, as on a table with no rows or after a condition that keeps no row, it takes a key of any number of values, which it does not read; a key whose count of values that the data or the arguments decide is not known to be theirs is refused too"
        }
    }
}

/// The rules whose clause, the words that follow the statement in a refusal, is Polars' or
/// Python's own error and not dageist's words.
const CLAUSES_QUOTING_POLARS: &[Rule] = &[];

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
                "Expr.arr.min" => "has no smallest value for",
                "Expr.arr.max" => "has no largest value for",
                _ => "cannot reverse",
            };
            format!(
                "Polars {what} an array of {}, which it implements for whole numbers and floats only, and panics",
                dtype_name(element)
            )
        }
        ("Expr.list.mean", Dtype::List(element)) if **element == Dtype::Float16 => {
            format!(
                "Polars has no mean for a list of {}, and panics",
                dtype_name(element)
            )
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
                format!(
                    "Polars casts {} to numbers field by field and panics where it reads the rows",
                    dtype_name(receiver)
                ),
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
        return Some((
            Rule::SeedIsUnsigned,
            format!(
                "the seed {seed} is below nothing, which Python cannot convert to the \
                 unsigned whole number it passes to Polars"
            ),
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
            "the dtype shifted and the dtype of the fill have none in common".to_owned(),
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
            format!(
                "{} is read at a place that is {}, which Polars panics on",
                dtype_name(receiver),
                dtype_name(argument)
            ),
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
            format!(
                "Polars has no set of {} to meet {} with, and panics",
                dtype_name(receiver),
                dtype_name(argument)
            ),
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
            format!(
                "the angle of a point is asked of {}, which Polars cannot read as numbers",
                dtype_name(struct_)
            ),
        ));
    }
    (entry == "Expr.is_in"
        && parameter == "other"
        && nesting_level(receiver) == nesting_level(argument))
    .then(|| {
        (
            Rule::IsInTakesAList,
            format!(
                "{} is looked up in {}, which is nested as the value is",
                dtype_name(receiver),
                dtype_name(argument)
            ),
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
        return constants.iter().find_map(|(name, constant)| match constant {
            Constant::NotConstant => Some((
                Rule::ArrayCutIsOfAConstant,
                format!("`{name}` is no constant whole number, which Polars needs to cut an array as an array"),
            )),
            Constant::Calculation => Some((
                Rule::ArrayCutIsOfAConstant,
                format!("`{name}` is a calculation, which Polars panics on where it must read a constant whole number"),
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
                    Some((
                        Rule::ArrayPlaceIsInTheWidth,
                        format!(
                            "the place {place} is beyond arrays of {width}, which Polars refuses"
                        ),
                    ))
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
        Dtype::Date
            | Dtype::Time
            | Dtype::Datetime(..)
            | Dtype::Duration(_)
            | Dtype::Decimal(..)
    )
    .then(|| {
        (
            Rule::ArrayCutKeepsItsDtype,
            format!(
                "Polars gives the rows of an array of {} cut as an array as the whole numbers they are stored as, and the schema as {}",
                dtype_name(element),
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
