//! What the tables say they do not cover, which the target does not hold them
//! to.
//!
//! The tables are measured one combination at a time, on columns of three rows
//! with a null, by running each in `select` and in the position that holds it
//! (the tables reference of the `dageist-catalogue` skill says what they hold). A disagreement that
//! comes from something they were not measured on is not a defect of them. Each limit below names
//! what it is, says which way it excuses a disagreement, and is counted when it does, so that a
//! limit that excuses everything shows. A disagreement no limit explains is a finding.
//!
//! A limit excuses a disagreement only when it is the cause of it. The tables always say where they
//! refused, and the location must lie inside the expression that holds what the limit is about.
//! Where the feature may be there beside another cause, Polars is asked: the case is run again
//! without the feature, with no `explode` or with each literal a column of its dtype, and the limit
//! excuses it only where that shows the feature is why. Polars says where only when it refused
//! while it built the step and resolved its schema, and then not always: a refusal of the whole
//! step has the step for its location. A refusal of the rows (the empty table's too) or a panic has
//! none, and for those the reason and the feature in the case are what there is; a limit that can
//! only be gated so says it in its documentation, and its tests gate the reason. A feature
//! elsewhere in the case excuses nothing. Whether a limit applies does not depend on the order the
//! limits are asked in, and a case that two apply to is excused by both.
//!
//! A limit is never for a subexpression Polars skips. Where the tables refuse a subexpression and
//! Polars allows the step, the target first asks Polars about the subexpression as it is
//! written ([`super::probe`]): a subexpression that Polars does not evaluate is not a limit
//! of the tables, for the editor holds every subexpression to its types. A limit is for what
//! Polars evaluates and accepts, which the subexpression alone does not show, such as a
//! literal it broadcasts or the nulls that the sample's rows leave, and for the
//! other direction, where the tables allow and Polars refuses. The limits are
//! asked after the subexpression as written and before the probes apart from the case,
//! which cannot tell what Polars evaluates from what it skips.

use dageist_catalog::allowed::Representative;
use dageist_editor::document::{Document, Step};
use dageist_editor::document::{checked_call, checked_expression};
use dageist_engine_contract::Stage as TableStage;
use dageist_engine_contract::{
    Call, DocumentDtype, Expression, Location, Root, Segment, StepId, TimeZonePolicy, Value,
};
use dageist_polars::polars_types::try_to_polars_dtype;
use dageist_polars_fuzz::entry_of;
use dageist_polars_fuzz::polars_example_dtype;

use super::asked;
use super::case::Case;
use super::frames::Frames;
use super::frames::stand_in_column;
use super::literal::{
    LiteralCause, call_with_columns, class_of, expression_with_columns, located_operands,
    operand_causes, root_is_a_literal,
};
use super::observe::{
    Observed, Refusal, SCHEMA_SAYS, Stage, Tables, is_the_targets_own, observe, observe_checked,
    observe_probe,
};
use super::predict::{Prediction, Refused, Source, Verdict, predict};
use super::probe::{is_the_same_comparison, same_reason, settle_in_the_position};
use super::structs::Structs;

/// A limit of the tables, and what it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// `Expr.over`'s `mapping_strategy` `explode` gives a different number of
    /// rows, so their length does not match another expression's. The tables do not measure
    /// operations on such operands. Polars refusing the rows, with a reason about lengths, cannot
    /// be placed, so the reason gates it, and an `explode` in the case is its cause only where
    /// Polars stops refusing for lengths when the case is run again with each `explode` undone; the
    /// tables refusing is placed, inside an expression that holds an `explode`.
    AnExplodeChangesTheLengths,
    /// A literal is a scalar, which Polars broadcasts and casts as it does not a column: it
    /// accepts a string compared with a numeric literal, or a window over a constant, where a
    /// column of the dtype is refused, and joins it with a column of other length. The tables
    /// measure an argument as a column of the dtype, except the values of `shift` and a pivot's
    /// group. The tables refusing what Polars allows, at a call that follows a literal or is given
    /// one. At execution, the refusal can also be inside what a call after a literal is given. The
    /// literal is why only where Polars refuses the case for the tables' reason once each literal
    /// at that location is a column of the dtype Polars gave it, and nothing else is changed:
    /// Polars allowing the column too is a subexpression it skips for another cause, which a probe
    /// or another limit settles. A pivot's aggregate reads no column to stand in, so it is not
    /// this.
    ALiteral,
    /// A pivot's aggregate, and what a group by gives its aggregates and its `having`, is run on
    /// the values of each group, not on a column in `select`, and Polars uses other kernels for
    /// them: it takes the `max` of a `Struct` there, which `select` refuses, and compares, casts
    /// and windows what `select` does not.
    ///
    /// What the form of a call decides is held to Polars in the grids of
    /// `tests/document/group_kernels_grid.rs` and modelled by the walk: the key of a window in
    /// `agg` and `having` is elementwise, and no literal that a method maps or replaces the
    /// values of is given values beside it. What stays is the limit, and each of its causes has
    /// a control that Polars gives or is the empty table:
    /// - A table with no rows has no groups, and the values of an aggregate over no rows have no
    ///   dtype. The cause is Polars refusing the empty table, with no location, for an operation
    ///   not supported, a null dtype, or a cast to `null`. For a null literal or a column of Null
    ///   inside an aggregate, these refusals stay with this limit. The same is true of the dtypes
    ///   that the kernels give against the schema. The empty table has no rows to show them. For
    ///   this reason, no grid can hold them.
    /// - Polars refusing the rows, with no location, of a pivot's aggregate that holds a quantile
    ///   whose share is written as a string. A select parses that string. The kernel that takes the
    ///   values of a group does not parse it.
    /// - Polars refusing a step that groups, for one of these causes. One is a replacement given a
    ///   pattern for each row, which its kernels do not yet implement. The others are a count or an
    ///   index cast for each group, and the lengths of the operands of a string replacement. The
    ///   limit applies where Polars does not refuse the same aggregates and predicates, as items of
    ///   a `select` of the same frames, for that objection. The control is that select, which
    ///   Polars runs. The rules of the walk do not reach what the data decide in a group of more
    ///   than one row. The grid's sample cannot fix that.
    /// - The tables refusing, at a call after the group by, what Polars allows. The control is the
    ///   same expression as the item of a `select` of the same frames. Where Polars refuses it
    ///   there for what the tables say, the group is why the refusal does not stand. The control
    ///   needs no list of reasons. A pivot's aggregate reads no column to stand in a select, so the
    ///   gate accepts certain reasons there. These are a dtype that an operation does not support,
    ///   or a function that makes a `Duration` and expects an integer or a float dtype. They are
    ///   also a comparison, an operation, an evaluation, a cast, a struct field and the lengths of
    ///   a window over a group. Other reasons are a replacement pattern per row, duplicates in what
    ///   a replacement replaces and two dtypes with no supertype. The last reasons are a fill by a
    ///   strategy for a dtype, and a schema that says another dtype than the rows give.
    /// - The tables refusing a failed cast, which Polars allows, in a pivot's aggregate. The limit
    ///   covers these casts:
    ///   - The cast of the values that a replacement lists.
    ///   - A cast of a literal.
    ///   - A cast that follows a comparison or an arithmetic with a null.
    ///   - A cast that follows a bitwise call of integers given a null.
    ///   - A skew or a kurtosis in those contexts, which cast what they follow to a float, as a
    ///     cast does.
    ///   - The cast of the string of a count or an index. A fill with a string literal after the
    ///     call that counts makes that string.
    ///   - The cast of the numeric values of a group, which the first method casts or fills to a
    ///     string. A fill, a reverse, a sort, a drop of the nulls, a running maximum or minimum or
    ///     one value picked may follow that call. The strings parse as the numeric values.
    ///   - The cast of the values of a group that the first method formats with a format of digits
    ///     alone, such as the year. These strings parse into a numeric dtype.
    ///   - The cast of what a column of the dtype Null is compared or calculated with, which stays
    ///     null.
    ///
    /// The limit also covers a cast of a value that literals alone make through a function for a
    /// `Date`, a `Datetime` or a `Duration`. For this, the same expression, executed through the
    /// cast in a select on the sample, must cast without a failure. There it casts a null or a
    /// numeric value, not a string of a group.
    AGroupAggregate,
    /// A key that is wholly a scalar, an aggregate or a null, need not be elementwise. Polars
    /// allows in it what a key may not hold, such as a running count under a `last`. The tables
    /// measured the entry as the whole key. The tables refusing it, with a reason about
    /// elementwise, placed inside that key. A key that holds an aggregate beside a column, or a
    /// column compared with a null, is refused by a named rule, and is not this.
    AScalarInAKey,
    /// Polars decides some comparisons while it coerces the types, before it asks whether a join's
    /// key is elementwise, and what it leaves depends on the dtypes and on what the comparison
    /// follows, which the tables did not measure and the named rule, which holds what the evidence
    /// settles, does not model. A comparison with a null literal becomes a null. Where what is
    /// compared is a scalar, the result is a plain null. Elsewhere it is a null repeated to the
    /// length of what is compared, which is not elementwise. The rule refuses a column compared
    /// with a null. Execution finds an aggregate compared with a null, or a comparison that follows
    /// one. Where the dtype of a value cannot hold some literals, Polars decides an `eq_missing` or
    /// an `ne_missing` of the two the same way. These literals are an integer that some dtype
    /// cannot hold, negative or `> 127`, and a float with a fractional part. A literal that Polars
    /// casts to one of the two is also such a literal. Where the dtype can hold the literal, Polars
    /// keeps the comparison. A literal counts as the cast of its value to its dtype. This holds for
    /// an integer, and for a float of 32 or 64 bits that casts exactly to its integer or fraction.
    /// A `Float16` literal, a `Boolean` literal and a string that is not numeric are kept. A float
    /// that does not cast exactly is kept too. None of these is a cause. The rule refuses the
    /// comparison where the value is a column of a dtype that the rule knows. Polars then gives a
    /// constant repeated to the length of the column. The rule does not refuse it where the value
    /// is a scalar, as an aggregate is. Where the dtype of the scalar cannot hold the literal,
    /// Polars gives a plain constant that a key may be. The dtype of an unsigned count is an
    /// example. Where the dtype of the scalar can hold it, Polars keeps the comparison. The
    /// aggregate beside the column then makes the key not elementwise. Polars refusing the join as
    /// not elementwise, with no location, in a case whose join key holds a comparison with a null
    /// literal, or one of those, at any depth.
    ANullComparisonInAKey,
    /// The tables ran every call on columns that hold values. They did not measure what Polars does
    /// with a call whose operands are all null. Such a call gets no value of the dtype that the
    /// tables refuse at execution. A shift fills with a null unless it is given a value, and the
    /// sample's three rows decide what is left: the target follows the rows of the sample through
    /// the expression. A column that is the root of an expression holds a value in each row. For
    /// `a` and `b`, the middle row holds a null. A shift moves the rows down for a positive `n` and
    /// up for a negative `n`. The rows that it empties hold its `fill_value`, or a null where it
    /// has no `fill_value`. A running sum or maximum, and the components of a date, keep each row
    /// at its index, and a null stays null there. `is_null`, `is_not_null` and `cum_count` give a
    /// value in every row. A comparison, a subtraction, an `offset_by`, a condition and a window
    /// that is not an `explode` keep the index of each row. What these rows hold is unknown. Where
    /// an aggregate leaves one row, each of these calls broadcasts it over the sample's rows. Any
    /// other call leaves nothing known. A function that makes a `Date`, a `Time` or a `Datetime` of
    /// subexpressions gives a null in each row where a column subexpression is null. It also gives
    /// a null in each row for a string column, which is not numeric. A count since the Unix epoch
    /// keeps the nulls of what it counts. A drop of nulls on rows that are all null leaves no rows,
    /// so a call that follows gets no value, as with a null. The first and the last take a row (the
    /// first or last that is not null, where they skip nulls), the minimum and the maximum are null
    /// of rows that are all null and a value of any that holds one, and a sum is not known of rows
    /// that are all null. The tables refusing, at execution, at a call that follows an expression
    /// whose rows are all null, or is given one. A comparison of a list with a `Boolean` is refused
    /// after zero, one or two shifts of the sample and allowed after three. Nulls that Polars folds
    /// whatever the rows are, as those of a comparison with a null, are no matter of the sample: a
    /// probe settles them. A literal that holds a value is a scalar, where the sample's columns
    /// hold three, so a shift that moves it away leaves a null.
    AShiftThatLeavesNulls,
    /// Whether values of different lengths combine depends on the rows. For example, the sub-lists
    /// of two rows do not. The tables measured this on one sample. Polars refusing the rows with a
    /// reason about lengths, in a case with no `explode`, or one that Polars refuses for lengths
    /// still when each `explode` is undone.
    TheLengthsOfTheRows,
    /// A debug build of Polars panics where an arithmetic overflow wraps in a
    /// release build, on keys the tables did not measure. A limit of a debug build
    /// only: campaigns run as Polars' release runs, where the overflow wraps.
    AnOverflow,
    /// Polars raises an integer to a power with the exponent as a `UInt32`. For this reason, it
    /// refuses a negative integer exponent of an integer at execution. The exponent is a value. The
    /// tables measured it as its dtype and the integer `1`. Polars refusing the rows with a failed
    /// cast to `u32`, which has no location, in a case with a `pow`. The exponent there is a
    /// negative integer literal, or holds a subtraction, a negation, a not or a difference. These
    /// calls can make the values of a column negative. The sample's rows are 1, a null and 3, and a
    /// sum or a product of them stays `>= 0`. An integer literal past 4294967295 fails the same
    /// way, which the walk does not refuse because it reads no literal value: the cases of the
    /// fixed seed that hold one are excused here, and an integer literal past the width is a gap of
    /// the walk and not one the data decide.
    ANegativeExponent,
    /// `to_integer` takes a base `2 <= base <= 36` when it parses a string. At execution, Polars
    /// refuses a base outside that range, as 0 and 1 are. It also refuses a base that is a string
    /// but no integer. The rows decide this where the base comes from them. The base of a call or a
    /// column is a value of each row. The tables measured it with a base of 10 and a string of
    /// digits. Polars refusing the rows, with no location, in certain words. The words are those of
    /// an invalid base, or of a base that does not cast to a 32-bit integer. The case holds a
    /// `to_integer` whose base reads a column. Polars stops refusing where each such base is the
    /// integer `10`, which is the control. A base given as a literal is constant over the rows.
    /// This limit does not excuse it. The limit also leaves out a non-numeric string parsed with a
    /// base of 10. The base is not the cause there. The kept cases parse the string with `strict`
    /// off, so that each holds one refusal: with it on, Polars names the invalid base or the failed
    /// parse of the string by whichever of its threads comes first, which the comparison of the
    /// engine with the asker does not take as one.
    ABaseThatIsNoBase,
    /// Polars reads how many values `top_k` and `bottom_k` keep, and the step and offset of a
    /// list's `gather_every`, as a 32-bit index. For this reason, it refuses a negative count, or
    /// one beyond the index, at execution. It does this in some contexts of a step and not in
    /// others. The tables measured these counts with `1`. For a plain column of a `select`, Polars
    /// says that a negative count is an invalid value of `k`. An example is
    /// `invalid value of 'k' in top_k: Int32(-1)`, and `bottom_k` is the same. There it allows one
    /// beyond the index. In a group or after a literal, it says that the cast of either to
    /// `u32` failed. Polars refusing the rows, with no location, in one of those words. The
    /// value that they name is a literal count of a `top_k`, a `bottom_k` or a list's
    /// `gather_every`. That count is negative or `> 4294967295`. With each matching count
    /// changed to 1, Polars makes no such refusal.
    ACountNoIndexHolds,
    /// A literal is given a dtype that its value does not cast to. Examples are an integer past the
    /// dtype's edges, a float that overflows it, and a string that does not parse into it. A string
    /// given `Boolean` is one more. A float with a fractional part given to an integer dtype is
    /// truncated by the cast and is no such literal. As Python's `lit` does, the step engine builds
    /// the literal by casting the value to the dtype strictly. For this reason, the step is refused
    /// when it is built, before any table is asked. The tables measured literals of a dtype that
    /// holds `1`. The limit excuses Polars refusing the schema with a failed cast or an unsupported
    /// cast, in a case that holds such a literal. It applies where the case, run again with each
    /// such literal made `1` of its dtype, is not refused for either.
    ALiteralThatDoesNotCast,
    /// A value of the dtype Null, a column or a literal, given that dtype explicitly or not, or
    /// what a call gives that dtype, is an operand of `and`, `or` and `xor` that the tables allow,
    /// giving a `Boolean`, as `select` shows. Polars treats it in ways `select` hides. It negates
    /// what a bitwise call combines operand by operand, because the negation of a conjunction is
    /// the disjunction of the negations. Each operand is thus given a `not`, which Polars refuses
    /// for the dtype Null. Polars refusing the rows with the reason that the dtype Null is not
    /// supported in `not`, which has no location. The case holds a `not` after a run of `and` and
    /// `or`. A call of the run has a null operand, by the dtypes that the tables give. A null goes
    /// on from there through the later `and` and `or`. It gives a filter's predicate the dtype
    /// Null, which Polars refuses with the reason that a predicate must be a `Boolean`. An `and`
    /// with a null operand does so, as does an `or` of nulls. The dtype goes on through the `and`
    /// and the `or` that follow it. Such a predicate ends in bitwise calls, and the first of them
    /// has a null operand. An `or` or an `xor` of a `Boolean` and a null is a `Boolean`.
    ABitwiseCallOnANull,
    /// A `UInt128` is compared with a `Decimal` by casting it to `decimal[38,0]`,
    /// which holds up to 38 digits, and a `UInt128` holds more. The sample's values
    /// are within the decimal, so the tables did not measure a value beyond it. A subtraction of
    /// unsigned values with a negative result wraps to such a value. Polars refusing the rows with
    /// a failed cast of `u128` to a decimal, which has no location, in a case that holds a
    /// subtraction.
    AValueBeyondADecimal,
    /// Polars refuses to divide a `Decimal` by zero, where an integer divided by zero is null and a
    /// float is infinite: the divisor is a value, which the tables measured as the dtype and the
    /// sample's values, none of them zero. A remainder or a difference of the sample's values can
    /// be. Polars refusing the rows with the reason that it divides a Decimal by zero, which has no
    /// location, in a case with a Decimal as a column, that holds a division, a floor division or a
    /// remainder. The empty table holds one too: the sum of no rows is zero.
    ADivisionByZero,
    /// Polars panicking has no location, and is gated by its reason. A panic of Polars is an
    /// internal check that failed. The tables record one for the query plan Polars made of a
    /// combination in `select`, and the plan of another context may not reach it; a combination of
    /// what they measured singly, such as two keys of a window, may reach another.
    APanic,
    /// The other table's key is made of the dtype its expression gives on its own, and the join may
    /// resolve the expression to another, as the precision of a decimal that a null is taken from.
    /// Polars' message names the decimal, and the refusal is of the step.
    AJoinKeyDtype,
    /// A window whose receiver holds another window is run by Polars in the aggregation context of
    /// the outer one, where a key that is not elementwise is refused; the tables measured one
    /// window. The receiver is what comes before the outer `over` in its expression, with the
    /// arguments of those calls. Polars refuses the rows, so there is no location and the reason
    /// gates it.
    AWindowOverAWindow,
    /// The tables hold the schema of a method and what its rows give as one thing, and refuse a
    /// method whose schema says another dtype than its rows give: the target's own comparison, not
    /// a refusal of Polars, which shows only where the method is the output of the step. Inside an
    /// expression that goes on from it or compares it, Polars evaluates the method and the step's
    /// rows do not show the difference; and a sort key or a join's key is never an output of the
    /// step, which a probe of the call on a column in the key may show refused as well, and then
    /// settles it. The tables refusing, with the reason that the schema says one dtype and the rows
    /// give another, at a call that is not the last of the step's own expression or in a key that
    /// no probe settles, which Polars allows. A filter's predicate is no output of the step either,
    /// and Polars allows predicates that are no `Boolean` where it is given more than one.
    AHiddenSchema,
    /// Polars casts a bound of `clip` to the dtype it clips. It casts the values that `replace` and
    /// `replace_strict` list to the dtype they replace in. Both casts are as strict as Polars can
    /// make them. Polars refuses the rows when one of these holds a value that the dtype cannot
    /// hold. Such a value is a numeric literal without an explicit dtype that is out of range, or
    /// negative beside an unsigned dtype. It can also be a float value that is not an integer of
    /// the dtype, or is out of its range. An infinity or a NaN, as a logarithm to the base 1 or a
    /// root of a negative value gives, is one. The tables measured a bound and a listed value as a
    /// column of the sample's rows. Every numeric dtype holds the values there. Polars refusing the
    /// rows, with a failed cast that has no location, in a case whose refusal is the bound's or the
    /// listed value's: the case run again with the bounds of every `clip` undone and the values of
    /// every replacement made null is not refused for a failed cast. A table with no rows holds no
    /// value to cast, except for a bound that holds an aggregate, whose value over no rows, as the
    /// NaN of an entropy, is there: the empty table is asked for a `clip` so bounded.
    ABoundTheDtypeCannotHold,
    /// Polars casts a bound of `clip` to the dtype it clips, and a count of characters of a `str`
    /// method to an integer. A bound or a count whose values that dtype holds is cast whatever its
    /// own dtype is. Examples are a string that parses into that dtype, a list, and another dtype
    /// that holds only nulls. The tables measured a bound or a count as a column of the sample's
    /// rows. The strings there are durations, which fail to parse into a numeric dtype. No dtype
    /// holds the lists there. So the tables refuse the cast of a dtype to another, which the values
    /// of another bound pass. The tables refusing, at execution, a `clip` or a `str` method with a
    /// failed cast or a failed cast of a dtype, which Polars allows. The bound or the count there
    /// is not a bare column. The tables, asked again with the computed bounds of every clip undone
    /// and the computed counts the integer `1`, no longer refuse the call. A bound or a count that
    /// is a bare column holds the sample's rows, as the tables measured it, so a refusal that is
    /// its own is not this, whatever the other one is.
    ABoundWithValuesOfItsOwn,
    /// A drop of nulls can leave no rows, as one of a null literal does, so the rows do not show a
    /// schema that they contradict. The tables hold the schema of a method and what its rows give
    /// as one thing, and refuse a method whose schema says one dtype and whose rows give another,
    /// as the cube root of a null does, which is the target's own comparison and shows only where
    /// rows are given. The tables refusing, at execution, a schema that says one dtype while the
    /// rows give another, which Polars allows. The refused call is after a `drop_nulls` or a
    /// `drop_nans` in its expression, or in what the expression's root is given. The drop is
    /// why where Polars, asked again with each drop a fill of nulls forward, refuses the case for
    /// that reason.
    ADropLeavesNoRows,
    /// Polars refuses some dtypes of `and`, `or` and `xor` at the schema resolution of a select, a
    /// filter or a sort key. It accepts them in a join's key, as `date ^ int64` and `bool | int64`.
    /// The tables measured a bitwise call in select, and refuse it for the dtypes it is given. The
    /// tables refusing, with a reason that names the two dtypes, at a bitwise call in one of a
    /// join's own keys, which Polars allows. The key is why where Polars, asked to select that
    /// call, refuses it for the tables' reason. The select takes a column of each of the two
    /// dtypes, and the refusal is at the call. The control selects the call on the dtypes that the
    /// reason names. For an argument whose dtype the tables do not know, the control can use
    /// another dtype than the join does.
    ABitwiseCallInAJoinKey,
    /// Some calls cast strictly. Such calls are a strict `cast`, a test of closeness and a fill by
    /// a value or of NaN. The last two cast their operands to the supertype, as a strict cast does.
    /// A `str` method that is given a count of characters casts it to an integer in the same way.
    /// Such methods are `str.head`, `str.tail`, `str.slice`, `str.pad_start`, `str.pad_end` and
    /// `str.zfill`. A `replace_strict` asked for a dtype and given no default casts what replaces
    /// to that dtype in the same way. Given a default, it casts as a cast that gives a null does.
    /// Each strict cast among these refuses the rows when the dtype cannot hold a value of the
    /// column that it follows or gives. Such a value is a numeric value out of range, or a negative
    /// one beside an unsigned dtype. It can also be the infinity or the NaN of a float beside an
    /// integer, or a string that does not parse into the dtype. The tables measured a cast on the
    /// sample's rows. Every numeric dtype holds their values. A column computed from them can hold
    /// a value that they did not. A table with no rows can too. There, a root or a logarithm of the
    /// sum of no rows can give an infinity. Polars refusing the rows, the empty table's too, with a
    /// failed cast that has no location. The case has one of these calls: a strict `cast`, a test
    /// of closeness or a fill by a value or of NaN. A difference or a count of characters is also
    /// such a call. A strict replacement given a dtype and no default is one more. For a
    /// difference, the failed cast is of an unsigned integer to a signed one. A difference casts
    /// its operands to the dtype of its result, so Polars refuses a subtraction that wraps to a
    /// value beyond it. The control is the case run again with these changes. Each cast is made not
    /// strict and each test a comparison. Each fill and each such difference becomes a fill
    /// forward. Each count becomes the integer `1`, and each replacement is not asked for a dtype.
    /// Polars does not refuse the control for a failed cast. A literal is a scalar that Polars
    /// casts at schema resolution, so the refusal may be the schema's. It then names that scalar.
    /// Where it has a location, it names the strict cast that takes the literal. A date made of
    /// numeric literals is such a value, the first of January of the year 1 for 1, 1 and 1.
    ACastOfAValueTheDtypeCannotHold,
    /// `drop_nulls` and `drop_nans` leave the values that are not null or not NaN. A column that
    /// holds a null or a NaN thus has fewer values than the table has rows. Polars refuses to
    /// combine such a column with the table's rows or another expression's values. The tables
    /// measure the two in a context on a column that holds no null, where they drop nothing: how
    /// many values a column has is for its rows to say. Polars refusing the rows, with a reason
    /// about lengths that has no location (a replacement's `default` of other length than its input
    /// is one), in a case with a `drop_nulls` or a `drop_nans`: the case run again with each of
    /// them made a call that fills nulls forward, which keeps every value, is not refused for
    /// lengths.
    ADropChangesTheLengths,
    /// A window evaluates what it follows once for each group. What a replacement lists as the
    /// values of a column is then a list for each group. Where what it replaces is one value per
    /// group, as an aggregate is, Polars refuses that list as a replacement pattern per row. Where
    /// what it replaces is a scalar, as a literal is, Polars refuses the output, which has the
    /// length of the column. The tables measure a replacement in a context with the receiver's own
    /// rows, where the columns are one list. Polars refusing the rows, with a reason that names a
    /// pattern per row or an output of another length than its input, in a case that has a window
    /// and a replacement that lists the values of a column: the case run again with the values of
    /// each replacement made null literals is not refused for it.
    AReplacementOfColumnsInAWindow,
    /// A strict replacement that is given no default is held to more than one that is: it refuses a
    /// value that it does not list, which depends on the rows, and it refuses what it replaces when
    /// the dtype of that cannot become the dtype of what it follows, which a default lets pass. The
    /// tables measured it with a default and with what it replaces the column it follows. Polars
    /// refusing the rows or the empty table in a case with a `replace_strict` given no default. The
    /// refusal has no location. It is about an incomplete mapping, an empty list of values to
    /// replace, or values whose dtype cannot replace the column's. The case run again with each
    /// such call given a null default is not refused for it.
    AStrictReplacementGivenNoDefault,
    /// A replacement of every match refuses a null value where Polars takes the value as a scalar.
    /// Polars does so for a literal. Its streaming engine executes the rows in chunks, and it does
    /// so for a chunk of one row. The length of a chunk depends on how the rows are shared among
    /// the threads. The tables measured the value as a column of three rows in one chunk. Polars
    /// takes that column row by row, and a row with a null value stays unchanged. Polars refusing
    /// the rows or the empty table with the refusal that the value cannot be null, which has no
    /// location. The case holds a `str.replace_all`, or a `str.replace` given a negative count,
    /// which replaces every match. The case run again with the value of each made a string literal
    /// is not refused for it.
    AReplacementOfEveryMatchGivenANullValue,
    /// Polars replaces more than the first match only of a literal string and of a scalar: a
    /// pattern that is a regular expression, or a value that is many, is refused for a count above
    /// one. The tables measured the replacement of the first match, which is the count Python gives
    /// it by default. Polars refusing the rows or the empty table with the refusal that a
    /// replacement of a pattern or of many values with a count above one is not yet supported,
    /// which has no location, in a case with a `str.replace` that is given a count above one: the
    /// case run again with each count left out is not refused for it.
    AReplacementOfMoreThanTheFirstMatch,
    /// A share outside 0 to 1, which a quantile of a group by is given, is refused by Polars as it
    /// builds the step, and no table holds it: the tables measure a share inside. Polars refusing
    /// the schema for a quantile that should be between 0 and 1, in a step that has a quantile.
    AShareOutsideZeroToOne,
    /// A `having` casts the value it is given to a `Boolean` as it can, and a null is cast whatever
    /// its dtype, as every value of it is null. The walk follows three sources of a null through
    /// the calls that keep it. The sources are a null literal, a `Datetime` made with a null
    /// subexpression and the difference of a scalar. It follows no other null. The rule refuses a
    /// predicate that is null in another way, as a comparison with a null is, for its dtype. Polars
    /// allowing a `having` that the rule of the cast refuses, in a case where the predicate run in
    /// the group by of the case, with the test of whether it is no null, finds none that is.
    AHavingPredicateOfNulls,
    /// A string literal is a scalar. Polars' streaming engine broadcasts it over the rows of a
    /// table only where each chunk of them has at most one row. It never broadcasts it over a table
    /// with no rows. For this reason, it refuses a replacement of the literal that is given many
    /// values. It does not refuse the replacement of the string column that the tables measured, as
    /// that column's rows agree with the table's. How long a chunk is depends on how the rows are
    /// shared among the threads, so the three rows of the target's tables are refused at one thread
    /// and at two, where a chunk is longer than one, and pass at three and more. Polars refusing
    /// the rows, or the empty table, with the refusal that the value's length does not match the
    /// string's. That refusal has no location. The case has a replacement in an expression whose
    /// root is a literal. The case run again with each such literal a string column is not refused
    /// for it.
    ALiteralStringBesideManyReplacementValues,
    /// Polars' streaming engine refuses a replacement of a string of a scalar, a literal or an
    /// aggregate, that is given many values. It does so for the order key of a window and for a key
    /// inside it, at every thread count. In a select, it broadcasts the string over those values.
    /// The tables measured the replacement in select. Polars refusing the rows or the empty table
    /// with the refusal that the length of the value does not match that of the string, which has
    /// no location, in a case with a window and a replacement: the case run again with the value of
    /// each replacement made a string literal is not refused for it, and nor is it run again with
    /// each window made a fill.
    AReplacementOfAnAggregateInAWindowKey,
    /// A format writes the fields of the calendar and of the clock that a dtype has, and Polars
    /// refuses one it has no field for, such as a year for a `Time`, an hour for a `Date`, a field
    /// that does not exist, and any but the two ISO words for a duration. The tables measured the
    /// format `iso`, which every dtype takes. Polars refusing the rows or the empty table with the
    /// refusal that it cannot format the dtype with the format, that a duration has no such format
    /// or that the format is not a valid one, which has no location, in a case that holds a method
    /// that formats a `Datetime` as a string, given a format: the case run again with each format
    /// made `iso` is not refused for it.
    AFormatTheDtypeCannotWrite,
    /// A parse of a string to a `Date`, a `Datetime` or a `Time` that is given no format infers the
    /// format from the first value. Polars cannot do this where a join's key must be elementwise.
    /// It refuses the key as it builds the join, whatever the rows. The tables measured the parses
    /// given a format. Polars refusing the schema of a join with the refusal that every key must be
    /// elementwise, which has no location, in a case whose key holds a parse given no format: the
    /// case run again with each parse given a format is not refused for it. The grid of the string
    /// parses holds the same refusal in each context of a join's key, as a `Known` line.
    AFormatPolarsInfersInAJoinKey,
    /// `dt.replace`, and the functions that make a `Date`, a `Datetime`, a `Time` or a `Duration`
    /// of subexpressions, cast each subexpression they are given to an integer of the width of the
    /// subexpression and refuse a value outside the calendar's range, and one that does not
    /// cast, at execution, so what they do with a subexpression that is no numeric literal
    /// depends on the values of the rows. The tables measured the column that stands for an
    /// argument, whose values are 1 and 3, or true and false, of which false is a day of 0 that
    /// no date has. Polars refusing the rows or the empty table for invalid components of a date or
    /// a time, or for a value that does not cast. The refusal has no location, and the case has a
    /// call given a subexpression. The case run again with each subexpression made the integer `1`
    /// is not refused for it. The tables refusing a call at execution for invalid components, which
    /// Polars allows, in a case with a call given a subexpression. With each subexpression made the
    /// integer `1`, the tables no longer refuse it for them. With each made `false`, Polars refuses
    /// it for them, which shows that it evaluates the subexpression and does not skip it.
    ADateComponentThatDependsOnTheRows,
    /// `dt.cast_time_unit` to nanoseconds multiplies the count of a `Datetime`, and Polars refuses
    /// one outside the years that nanoseconds hold, such as the first of January of the year 1, at
    /// execution, so it depends on the values of the rows, which the tables measured as `Datetime`
    /// values of 1970 and after. Polars refusing the rows or the empty table in a case with a
    /// `dt.cast_time_unit` given nanoseconds. The refusal is that a cast of a `Datetime` from one
    /// time unit to nanoseconds failed. It has no location. The case run again with each time unit
    /// made milliseconds is not refused for it. A `Datetime` cannot overflow in milliseconds.
    ADatetimeBeyondTheRangeOfATimeUnit,
    /// Polars shifts a `Datetime` scalar with the value that fills it, whatever the time zone of
    /// the fill. A function of literals alone or an aggregate of a column makes such a scalar.
    /// Polars takes the physical value of the fill as it is. Its schema names the time zone of the
    /// receiver and so do the rows in memory; the streaming engine gives rows in the time zone of
    /// the fill for an aggregate and for a `Datetime` of literals in `with_columns`, and the time
    /// zone of the receiver for a `Datetime` of literals in a `select`. The streaming engine panics
    /// when the same shift follows a `Datetime` column, which the tables record and the named rule
    /// that `Datetime` values share a time zone refuses for every receiver. The rule is the tables'
    /// own, so the disagreement is of a rule that refuses what Polars allows. It is at a filled
    /// shift whose receiver is a scalar.
    ADatetimeOfOneValueFilledInAnotherTimeZone,
    /// Polars folds a comparison or an arithmetic with the null literal into a null. It does this
    /// before it runs what the call followed or what an argument was made of. Thus Polars never
    /// evaluates a subexpression inside it. `h + null` and `null + h` are a null whatever `h` is,
    /// and what is made of it is made of a null. The tables judge the subexpression as written and
    /// refuse a call for the dtype of what it is given. Polars allowing the step, where the refused
    /// call is given an expression that holds such a call, at any depth, with another call after it
    /// (a fold that ends an expression leaves a null literal, a literal's), and Polars refusing the
    /// case run again with each such call left out (a null receiver is replaced by the other
    /// operand) for the reason the tables gave, where it lies inside the expression that holds the
    /// refused call or has no location: the fold is then why Polars allows it. A case that is the
    /// same without them, or that Polars still allows or refuses for another reason, is excused by
    /// nothing, and a call that follows a fold in its own expression is a probe's, which asks it of
    /// a value of its dtype. A panic is the panic limit's, whatever its control shows.
    ASubexpressionPolarsFoldsToANull,
    /// An index that a gather takes beyond what it follows is refused by Polars at execution, and
    /// every index is, where the table has no rows, where the tables measured a gather that gives a
    /// null for it. Polars refusing the rows or the empty table with the words for an index out of
    /// bounds, which have no location, in a case with a gather, or a list's or an array's `get`,
    /// that is not told to give a null, where the case run again with each told to is no longer
    /// refused for them: the indices the rows leave it are why. An index given as a literal beyond
    /// the width of an array is the rule `array-place-is-in-the-width`'s, which Polars refuses at
    /// schema resolution.
    AGatherIndexOutOfBounds,
    /// A count of values that the data or the arguments decide is a scalar, or the rows, by what
    /// the values are made of, as a test of a struct is, which is never null, a comparison with a
    /// null, and a column of the dtype Null: no rows the sample can give, nor ties, nor a null in
    /// every column, make it another, so it is no count that is the rows by chance. The tables
    /// refuse a count where the rows or a scalar are needed, or beside values of another count.
    /// Polars allows it where it is a scalar, which it broadcasts. The tables refusing a count, or
    /// a rule about counts doing so, in a case that holds one count, which Polars allows on the
    /// sample's rows and on twelve rows, on four rows that tie and on rows where every column holds
    /// a null.
    ACountNoRowsChange,
    /// `struct.json_encode` writes a value of any dtype as a string, and a numeric value as its
    /// digits. A pivot's aggregate then parses those digits as the numeric values of a group. The
    /// sample's string, a duration, does not parse so. The tables measured the call on the sample's
    /// strings. The tables refusing, in a pivot with a `struct.json_encode`, a string that cannot
    /// be cast to a numeric dtype, which Polars allows.
    AJsonOfANumberInAPivot,
    /// A control makes every count of an item another at once. It changes the rows and the numeric
    /// values that decide each of them. Where the item holds a count in more than one location,
    /// Polars refusing it for lengths then shows that a count is the rows by chance, and not that
    /// the one the tables refused is. The tables refusing a count, or a rule about counts doing so,
    /// in a case that holds a count in more than one location of the item the refusal is in, which
    /// Polars allows on the sample's rows and refuses for lengths once the counts are made another.
    SeveralCountsInOneItem,
    /// Polars does not run the key of the left table in an inner join where every key of the
    /// other table is null. No key can match a null key, so the join gives no rows. Polars thus
    /// never evaluates a key that it would refuse. The tables measured the keys of a join with its
    /// columns of nulls on the other side. Polars refusing the join with its join type made a left
    /// join, which evaluates the key, for the reason the tables gave of a key of the join, where it
    /// allows the inner join.
    AJoinKeyPolarsDoesNotRun,
    /// A comparison with a struct, or a `str` method on one, gives a struct and not a Boolean.
    /// Polars takes such a struct for a condition's predicate and runs neither branch. Thus it
    /// never evaluates a subexpression in a branch. The tables measured a comparison as giving a
    /// Boolean, and judged the branches. The tables refusing a subexpression of a branch of a
    /// condition whose predicate holds a struct or a call that makes one, which Polars allows,
    /// where the case run again with each predicate a `true` literal is refused for the same
    /// reason: the predicate is then why Polars allows it.
    AStructTakenForAPredicate,
    /// `list.to_array` makes arrays of the width it is given. Polars refuses it at execution where
    /// a sub-list of the column is of another length. The sample has sub-lists of two values and of
    /// one value, so no width suits them all. The tables measured the arrays that sub-lists of
    /// equal length make. Polars refusing the rows with the words for a width that not all elements
    /// have, where the case holds a `to_array` of that width. With each such `to_array` made a
    /// `head` of that many values, the case is no longer refused for those words. A `head` keeps
    /// the sub-lists as they are, so the width is then why.
    AnArrayWidthTheListsDoNotHave,
    /// The tables measure what a call is given as an element with an integer cast to the dtype of
    /// the element, and an integer cannot be cast to the dtype Null, which a null given as the
    /// element of a count of matches is, nor compared with the values of a list of another dtype
    /// than the null is written with; Polars takes that null as the element it is, which no list
    /// holds a value to equal. The tables refusing the cast of an integer to Null, or a comparison
    /// of the values with the null's dtype, at a `count_matches` that is given a null literal as
    /// its element, which Polars allows, where the tables stop refusing for it once the element is
    /// a null of the dtype the list's values have: the null's dtype is then why.
    ANullElementOfACount,
    /// A sample without replacement of more values than it follows is refused by Polars at
    /// execution, as a fraction of the values of lists outside 0 to 1 is whatever the rows are, and
    /// so is the default of a scalar on a table of no rows, where the tables measured one drawn
    /// with replacement. Polars refusing the schema, the rows or the empty table with the words for
    /// a sample larger than the population or for a fraction outside 0 to 1, which have no
    /// location, in a case with a sample that is not told to draw with replacement, where the case
    /// run again with each told to is no longer refused for them: what the sample follows is why. A
    /// control that the guard of the harness holds is no control, and shows nothing.
    ASampleBeyondWhatItFollows,
    /// `index_of` casts its element to the dtype of the values it follows without a loss and
    /// refuses an element that is a literal without an explicit dtype that does not cast so: a
    /// float literal beside a float dtype of fewer than 64 bits, and an integer literal of 2^11 or
    /// more in magnitude beside `Float16`, of 2^24 or more beside `Float32` and of 2^53 or more
    /// beside `Float64`. Polars' words are "cannot cast <integer> losslessly to <dtype>" or
    /// "cannot cast losslessly from dyn float to <dtype>". A receiver that is itself a literal
    /// without an explicit dtype, which an integer literal is cast to ("cannot cast <integer>
    /// losslessly to dyn float"), is excused too; an element with an explicit dtype beside such a
    /// receiver ("cannot cast losslessly from f32 to dyn float") is not. Polars refusing the
    /// schema with those words, in a case with an `index_of`. The case run again with the element
    /// of each made a null, which every dtype takes, is no longer refused for them. The literal is
    /// then why, where the tables cast it to the dtype of the values it follows.
    AnElementTheReceiverCannotTake,
}

impl Limit {
    /// Every limit, which the kept cases cover each by one.
    pub const ALL: [Self; 49] = [
        Self::AnExplodeChangesTheLengths,
        Self::ALiteral,
        Self::AGroupAggregate,
        Self::AScalarInAKey,
        Self::ANullComparisonInAKey,
        Self::AShiftThatLeavesNulls,
        Self::TheLengthsOfTheRows,
        Self::AnOverflow,
        Self::ANegativeExponent,
        Self::ABaseThatIsNoBase,
        Self::ACountNoIndexHolds,
        Self::ALiteralThatDoesNotCast,
        Self::ABitwiseCallOnANull,
        Self::ADivisionByZero,
        Self::AValueBeyondADecimal,
        Self::APanic,
        Self::AWindowOverAWindow,
        Self::AJoinKeyDtype,
        Self::AHiddenSchema,
        Self::ABoundTheDtypeCannotHold,
        Self::ABoundWithValuesOfItsOwn,
        Self::ADropLeavesNoRows,
        Self::ABitwiseCallInAJoinKey,
        Self::ACastOfAValueTheDtypeCannotHold,
        Self::ADropChangesTheLengths,
        Self::AReplacementOfColumnsInAWindow,
        Self::AStrictReplacementGivenNoDefault,
        Self::AReplacementOfEveryMatchGivenANullValue,
        Self::AReplacementOfMoreThanTheFirstMatch,
        Self::AShareOutsideZeroToOne,
        Self::AHavingPredicateOfNulls,
        Self::ALiteralStringBesideManyReplacementValues,
        Self::AReplacementOfAnAggregateInAWindowKey,
        Self::AFormatTheDtypeCannotWrite,
        Self::AFormatPolarsInfersInAJoinKey,
        Self::ADateComponentThatDependsOnTheRows,
        Self::ADatetimeBeyondTheRangeOfATimeUnit,
        Self::ADatetimeOfOneValueFilledInAnotherTimeZone,
        Self::ASubexpressionPolarsFoldsToANull,
        Self::AGatherIndexOutOfBounds,
        Self::ACountNoRowsChange,
        Self::AJsonOfANumberInAPivot,
        Self::SeveralCountsInOneItem,
        Self::AJoinKeyPolarsDoesNotRun,
        Self::AStructTakenForAPredicate,
        Self::AnArrayWidthTheListsDoNotHave,
        Self::ANullElementOfACount,
        Self::ASampleBeyondWhatItFollows,
        Self::AnElementTheReceiverCannotTake,
    ];

    /// Whether the limit is of what only a build with debug assertions does, which a
    /// build as Polars' release is built does not: a case kept for it replays there as
    /// one the tables and Polars agree on.
    pub const fn is_of_a_debug_build(self) -> bool {
        matches!(self, Self::AnOverflow)
    }

    /// The name a kept case is filed under.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::AnExplodeChangesTheLengths => "an-explode-changes-the-lengths",
            Self::ALiteral => "a-literal",
            Self::AGroupAggregate => "a-group-aggregate",
            Self::AScalarInAKey => "a-scalar-in-a-key",
            Self::ANullComparisonInAKey => "a-null-comparison-in-a-key",
            Self::AShiftThatLeavesNulls => "a-shift-that-leaves-nulls",
            Self::TheLengthsOfTheRows => "the-lengths-of-the-rows",
            Self::AnOverflow => "an-overflow",
            Self::ANegativeExponent => "a-negative-exponent",
            Self::ABaseThatIsNoBase => "a-base-that-is-no-base",
            Self::ACountNoIndexHolds => "a-count-no-index-holds",
            Self::ALiteralThatDoesNotCast => "a-literal-that-does-not-cast",
            Self::ABitwiseCallOnANull => "a-bitwise-call-on-a-null",
            Self::ADivisionByZero => "a-division-by-zero",
            Self::AValueBeyondADecimal => "a-value-beyond-a-decimal",
            Self::APanic => "a-panic",
            Self::AWindowOverAWindow => "a-window-over-a-window",
            Self::AJoinKeyDtype => "a-join-key-dtype",
            Self::AHiddenSchema => "a-hidden-schema",
            Self::ABoundTheDtypeCannotHold => "a-bound-the-dtype-cannot-hold",
            Self::ABoundWithValuesOfItsOwn => "a-bound-with-values-of-its-own",
            Self::ADropLeavesNoRows => "a-drop-leaves-no-rows",
            Self::ABitwiseCallInAJoinKey => "a-bitwise-call-in-a-join-key",
            Self::ACastOfAValueTheDtypeCannotHold => "a-cast-of-a-value-the-dtype-cannot-hold",
            Self::ADropChangesTheLengths => "a-drop-changes-the-lengths",
            Self::AReplacementOfColumnsInAWindow => "a-replacement-of-columns-in-a-window",
            Self::AStrictReplacementGivenNoDefault => "a-strict-replacement-given-no-default",
            Self::AReplacementOfEveryMatchGivenANullValue => {
                "a-replacement-of-every-match-given-a-null-value"
            }
            Self::AReplacementOfMoreThanTheFirstMatch => {
                "a-replacement-of-more-than-the-first-match"
            }
            Self::AShareOutsideZeroToOne => "a-share-outside-zero-to-one",
            Self::AHavingPredicateOfNulls => "a-having-predicate-of-nulls",
            Self::ALiteralStringBesideManyReplacementValues => {
                "a-literal-string-beside-many-replacement-values"
            }
            Self::AReplacementOfAnAggregateInAWindowKey => {
                "a-replacement-of-an-aggregate-in-a-window-key"
            }
            Self::AFormatTheDtypeCannotWrite => "a-format-the-dtype-cannot-write",
            Self::AFormatPolarsInfersInAJoinKey => "a-format-polars-infers-in-a-join-key",
            Self::ADateComponentThatDependsOnTheRows => "a-date-component-that-depends-on-the-rows",
            Self::ADatetimeBeyondTheRangeOfATimeUnit => {
                "a-datetime-beyond-the-range-of-a-time-unit"
            }
            Self::ADatetimeOfOneValueFilledInAnotherTimeZone => {
                "a-datetime-of-one-value-filled-in-another-time-zone"
            }
            Self::ASubexpressionPolarsFoldsToANull => "a-subexpression-polars-folds-to-a-null",
            Self::AGatherIndexOutOfBounds => "a-gather-index-out-of-bounds",
            Self::ACountNoRowsChange => "a-count-no-rows-change",
            Self::AJsonOfANumberInAPivot => "json-of-a-number-in-a-pivot",
            Self::SeveralCountsInOneItem => "several-counts-in-one-item",
            Self::AJoinKeyPolarsDoesNotRun => "a-join-key-polars-does-not-run",
            Self::AStructTakenForAPredicate => "a-struct-taken-for-a-predicate",
            Self::AnArrayWidthTheListsDoNotHave => "an-array-width-the-lists-do-not-have",
            Self::ANullElementOfACount => "a-null-element-of-a-count",
            Self::ASampleBeyondWhatItFollows => "a-sample-beyond-what-it-follows",
            Self::AnElementTheReceiverCannotTake => "an-element-the-receiver-cannot-take",
        }
    }

    pub const fn statement(self) -> &'static str {
        match self {
            Self::AnExplodeChangesTheLengths => {
                "an explode gives other lengths, which are combined with those of what follows \
                 it, and the tables did not measure that"
            }
            Self::ALiteral => "a literal is a scalar, which the tables measured as a column",
            Self::TheLengthsOfTheRows => {
                "whether values of different lengths combine depends on the rows, which the tables measured on one sample"
            }
            Self::AnOverflow => {
                "a debug build of Polars panics on an overflow of the values, which the tables measured on one sample"
            }
            Self::ANegativeExponent => {
                "Polars takes the exponent of an integer as a UInt32, so a negative one fails at \
                 execution. So does an integer literal above 4294967295, which the walk does not \
                 read. The tables measured the exponent with 1"
            }
            Self::ABaseThatIsNoBase => {
                "when it parses the strings of the rows, Polars refuses a base outside 2 to 36, \
                 such as 0 or 1. It also refuses a base that is a string but no integer. A column \
                 or a call of one can give such a base for some row, where the tables measured a \
                 base of 10"
            }
            Self::ACountNoIndexHolds => {
                "Polars reads the count of top_k and bottom_k, and the step and offset of a \
                 list's gather_every, as a 32-bit index. It refuses a negative count, or one \
                 beyond the index, at execution. Of a plain column it says that a negative count \
                 is an invalid value of k, and elsewhere that its cast to u32 failed. The tables \
                 measured these counts with 1"
            }
            Self::ALiteralThatDoesNotCast => {
                "the step engine casts the value of a literal to its dtype strictly when it \
                 builds the step. It refuses one that does not fit before the tables are asked, \
                 and they were measured with literals of a dtype that holds 1"
            }
            Self::ABitwiseCallOnANull => {
                "Polars checks the dtype Null of an operand of a bitwise call where select does \
                 not. It refuses it there, though the tables allowed the call as a Boolean"
            }
            Self::ADivisionByZero => {
                "Polars refuses to divide a Decimal by zero, which the sample's values never give the tables, though a sum of no rows is zero"
            }
            Self::AValueBeyondADecimal => {
                "a UInt128 beyond the digits of a decimal cannot be cast to it, which the tables measured on values within it"
            }
            Self::APanic => {
                "a panic of Polars depends on the query plan it makes, which another context may \
                 not make"
            }
            Self::AGroupAggregate => {
                "a pivot's aggregate, and a group by's aggregate or having, is run on groups with \
                 kernels of its own, not on a column in select. What the form of a call decides is \
                 held in the grids and modelled by the walk. What stays has a control. Its \
                 refusals of a null literal or a column of Null have no control. Nor do the empty \
                 table's refusals or the kernels' dtypes against the schema"
            }
            Self::AShiftThatLeavesNulls => {
                "a shift leaves nulls, so Polars gets no value of the dtype the tables refuse"
            }
            Self::ANullComparisonInAKey => {
                "Polars decides a comparison with a null in a join key while it coerces the \
                 types. It does the same with a scalar and a numeric literal that the dtype of \
                 the scalar cannot hold. By the dtype, the constant that it leaves may or may not \
                 be a key, which the rule does not wholly model"
            }
            Self::AScalarInAKey => {
                "a key that is wholly a scalar, an aggregate or a null, need not be elementwise \
                 in what it holds"
            }
            Self::AJoinKeyDtype => {
                "the join resolves a key to a dtype other than the one its expression gives on \
                 its own"
            }
            Self::AWindowOverAWindow => {
                "a window over a window is run in an aggregation context, where a key that is not elementwise is refused"
            }
            Self::AHiddenSchema => {
                "a method whose schema and rows differ in dtype is hidden by what goes on from it"
            }
            Self::ABoundTheDtypeCannotHold => {
                "Polars casts a bound of clip, and the values a replacement lists, to the dtype of what they follow and refuses a value that dtype cannot hold, which the tables measured only with values it holds"
            }
            Self::ADropLeavesNoRows => {
                "a drop of nulls can leave no rows, so the rows do not show the schema of what \
                 follows it"
            }
            Self::ABitwiseCallInAJoinKey => {
                "Polars does not check the dtypes of a bitwise call in a join's key as it does in select, so it accepts a call the tables refuse for them"
            }
            Self::ABoundWithValuesOfItsOwn => {
                "Polars casts the values of a bound of clip to the dtype it clips, and a count of characters to an integer, which the tables measured as the sample's rows, and a bound or a count with others passes"
            }
            Self::ACastOfAValueTheDtypeCannotHold => {
                "a strict cast refuses a value that its dtype cannot hold. A test of closeness, a \
                 fill by a value, a count of characters and a difference of unsigned integers \
                 cast their operands so. The tables measured it only with the sample's rows, \
                 whose values every numeric dtype holds"
            }
            Self::ADropChangesTheLengths => {
                "a drop of nulls or of NaNs leaves fewer values where the rows hold one, which the tables measured on a column that holds none"
            }
            Self::AStrictReplacementGivenNoDefault => {
                "a strict replacement given no default refuses a value it does not list and values of a dtype a default lets pass, where the tables measured it given a default and listing every value"
            }
            Self::AReplacementOfEveryMatchGivenANullValue => {
                "a replacement of every match refuses a null value where Polars takes it as a \
                 scalar, a literal or a chunk of one row. The tables measured the value as a \
                 column of three rows in one chunk"
            }
            Self::ADatetimeBeyondTheRangeOfATimeUnit => {
                "a cast of a datetime to nanoseconds refuses, at execution, one outside the years \
                 that nanoseconds hold. The tables measured datetimes of 1970 and after"
            }
            Self::ADatetimeOfOneValueFilledInAnotherTimeZone => {
                "Polars shifts a datetime that is a scalar, of literals alone or an aggregate, with a fill in another time zone, and names the zone of the receiver in its schema, where the streaming engine panics for a column of datetimes, which the tables measured"
            }
            Self::AJsonOfANumberInAPivot => {
                "a numeric value written as a JSON string is parsed as the value again. The \
                 tables measured the call on the sample's strings, which are not numeric"
            }
            Self::SeveralCountsInOneItem => {
                "every count of an item is made another at once. An item can hold a count in more \
                 than one location. Polars refusing such an item for lengths then does not show \
                 that the count that the tables refused is the rows by chance"
            }
            Self::AnArrayWidthTheListsDoNotHave => {
                "Polars makes an array of a width from the sub-lists that have it and refuses a \
                 sub-list of another length at execution. The tables measured sub-lists of equal \
                 length"
            }
            Self::ANullElementOfACount => {
                "the tables measure the element of a count of matches with an integer, which cannot be cast to the dtype Null that a null given as the element is, nor compared with a list of another dtype than the null is written with, where Polars takes the null as the element"
            }
            Self::ASampleBeyondWhatItFollows => {
                "at execution, Polars refuses a sample without replacement that is larger than \
                 what it follows. It also refuses a fraction of lists outside 0 to 1 whatever the \
                 rows are. It refuses the default of one on a table of no rows. The tables \
                 measured a sample drawn with replacement"
            }
            Self::AnElementTheReceiverCannotTake => {
                "Polars casts the element of index_of to the dtype of the values it follows \
                 without a loss. It refuses a literal without an explicit dtype that does not cast \
                 so. One is a float beside a float dtype of fewer than 64 bits. Another is an \
                 integer of 2^11, 2^24 or 2^53 or more in magnitude beside Float16, Float32 or \
                 Float64. A receiver that is itself a literal without an explicit dtype is excused \
                 too, where an integer literal is cast to it. An element with an explicit dtype \
                 beside it is not excused. The tables cast the literal to the dtype of the values"
            }
            Self::AStructTakenForAPredicate => {
                "Polars compares a struct field by field and gives a struct, which a condition takes for its predicate and runs neither branch for, where the tables measured the comparison as giving a Boolean and judged the branches"
            }
            Self::AJoinKeyPolarsDoesNotRun => {
                "Polars does not run the key of the left table in an inner join whose other table holds only null keys, which no key can match, where the tables measured the keys with columns of nulls"
            }
            Self::ACountNoRowsChange => {
                "a count of values that the data decide is a scalar by what they are made of, which no rows, ties or nulls in the columns change, where the tables measured counts that the rows decide"
            }
            Self::AGatherIndexOutOfBounds => {
                "at execution, a gather, or a list's or an array's get, refuses an index out of \
                 bounds for the rows that it follows. It refuses every index where the table has \
                 none. The tables measured one that gives a null for it"
            }
            Self::ASubexpressionPolarsFoldsToANull => {
                "Polars folds a comparison or an arithmetic with a null literal into a null \
                 before it runs what that call followed. So it never evaluates a subexpression \
                 inside it, where the tables judged the subexpression as written"
            }
            Self::ADateComponentThatDependsOnTheRows => {
                "at execution, dt.replace, date, datetime and time refuse a subexpression outside \
                 the calendar's range, or one that does not cast. This depends on the values of \
                 the rows, where the tables measured the values of one column"
            }
            Self::AFormatTheDtypeCannotWrite => {
                "a format writes the fields a dtype has and Polars refuses one it has none for, where the tables measured the format iso, which every dtype takes"
            }
            Self::AFormatPolarsInfersInAJoinKey => {
                "a parse of a string given no format infers it from the first value, so it is no \
                 elementwise call. Polars refuses it in a join's key, where the tables measured \
                 the parses given a format"
            }
            Self::AReplacementOfAnAggregateInAWindowKey => {
                "Polars' streaming engine does not broadcast a string of a scalar over the values \
                 of a replacement in the order key of a window. It does in a select, where the \
                 tables measured it"
            }
            Self::ALiteralStringBesideManyReplacementValues => {
                "a string literal is a scalar that Polars does not broadcast over a table with no \
                 rows. A struct of literals written as a string is one too. Nor does it broadcast \
                 it over the rows at every thread count. The tables measured the string as a \
                 column of the table's rows"
            }
            Self::AHavingPredicateOfNulls => {
                "a having casts a predicate that is null in every group whatever its dtype, and the walk follows only the nulls that a null literal, a datetime's null subexpression or the difference of a scalar make"
            }
            Self::AShareOutsideZeroToOne => {
                "Polars refuses a share outside 0 to 1 as it builds the step, which no table holds, as the tables measure a share inside it"
            }
            Self::AReplacementOfMoreThanTheFirstMatch => {
                "Polars replaces more than the first match only of a literal string and of a \
                 scalar. It refuses a count above one for a pattern or many values. The tables \
                 measured the replacement of the first match"
            }
            Self::AReplacementOfColumnsInAWindow => {
                "a window gives a replacement of columns a list of values for each group, which Polars refuses as a pattern per row, where the tables measured it in select"
            }
        }
    }
}

/// Whether the limits excuse nothing: set by `DAGEIST_FUZZ_STRICT=1`.
pub fn strict() -> bool {
    std::env::var_os("DAGEIST_FUZZ_STRICT").is_some_and(|value| value == "1")
}

fn is(call: &Call, id: &str) -> bool {
    call.entry_id() == id
}

const SCALAR_FORMS: [&str; 40] = [
    "Expr.has_nulls",
    "Expr.null_count",
    "Expr.n_unique",
    "Expr.count",
    "Expr.str.join",
    "Expr.sum",
    "Expr.min",
    "Expr.max",
    "Expr.len",
    "Expr.first",
    "Expr.last",
    "Expr.mean",
    "Expr.median",
    "Expr.std",
    "Expr.var",
    "Expr.quantile",
    "Expr.product",
    "Expr.skew",
    "Expr.kurtosis",
    "Expr.entropy",
    "Expr.arg_max",
    "Expr.arg_min",
    "Expr.nan_max",
    "Expr.nan_min",
    "Expr.all",
    "Expr.any",
    "Expr.approx_n_unique",
    "Expr.approx_quantile",
    "Expr.bitwise_and",
    "Expr.bitwise_or",
    "Expr.bitwise_xor",
    "Expr.min_by",
    "Expr.max_by",
    "Expr.dot",
    "Expr.index_of",
    "Expr.is_empty",
    "Expr.lower_bound",
    "Expr.upper_bound",
    "Expr.is_sorted",
    "Expr.get",
];

fn is_a_scalar_method(call: &Call) -> bool {
    SCALAR_FORMS.contains(&call.entry_id())
}

/// The expressions a call is given, by parameter.
fn operands(call: &Call) -> Vec<(&str, &Expression)> {
    fn collect<'a>(
        parameter: &'a str,
        value: &'a Value,
        found: &mut Vec<(&'a str, &'a Expression)>,
    ) {
        match value {
            Value::Expression(expression) => found.push((parameter, expression)),
            Value::List(items) => items
                .iter()
                .for_each(|item| collect(parameter, item, found)),
            Value::Pairs(pairs) => pairs.iter().for_each(|(key, entry)| {
                collect(parameter, key, found);
                collect(parameter, entry, found);
            }),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for given in call.arguments() {
        collect(given.parameter(), given.value(), &mut found);
    }
    found
}

/// The calls of an expression, and of the expressions inside it, as far as
/// `found` says, which is asked of each.
fn any_call(expression: &Expression, found: &dyn Fn(&Call) -> bool) -> bool {
    let calls = std::iter::once(expression.root())
        .filter_map(|root| match root {
            Root::Call(call) => Some(call),
            Root::Input(_) | Root::Hole => None,
        })
        .chain(expression.methods());
    calls.into_iter().any(|call| {
        found(call)
            || operands(call)
                .into_iter()
                .any(|(_, inside)| any_call(inside, found))
    })
}

fn is_a_scalar_method_or_a_null_literal(call: &Call) -> bool {
    is_a_scalar_method(call)
        || (is(call, "polars.lit") && matches!(call.argument("value"), Some(Value::Boolean(None))))
}

/// Whether `call` gives numeric values whatever the values it follows hold: a count, or the indices
/// or the runs of the values. Where they are cast to strings, the strings parse into a numeric
/// dtype again. The sample's strings, such as durations, do not.
fn gives_a_count_or_indices(call: &Call) -> bool {
    matches!(
        call.entry_id(),
        "Expr.count"
            | "Expr.len"
            | "Expr.n_unique"
            | "Expr.null_count"
            | "Expr.approx_n_unique"
            | "Expr.arg_sort"
            | "Expr.arg_max"
            | "Expr.arg_min"
            | "Expr.rle_id"
            | "Expr.cum_count"
    )
}

/// Whether the methods `methods` give numeric values of their own and then cast them to strings.
/// Such methods are a call that gives a count or indices, followed by a fill with a string literal.
/// The fill casts those values to strings. The strings then parse into a numeric dtype, which the
/// sample's strings do not.
fn makes_a_string_of_a_count(methods: &[Call]) -> bool {
    methods
        .iter()
        .position(gives_a_count_or_indices)
        .is_some_and(|counted| methods[counted + 1..].iter().any(is_a_fill_with_a_string))
}

/// Whether every call of `methods` keeps each value as it is and takes none away.
fn keeps_each_value(methods: &[Call]) -> bool {
    methods.iter().all(|method| {
        matches!(
            method.entry_id(),
            "Expr.forward_fill"
                | "Expr.backward_fill"
                | "Expr.reverse"
                | "Expr.sort"
                | "Expr.drop_nulls"
                | "Expr.first"
                | "Expr.last"
                | "Expr.min"
                | "Expr.max"
                | "Expr.cum_max"
                | "Expr.cum_min"
        )
    })
}

/// The directives of a format that write digits alone.
const DIRECTIVES_OF_DIGITS: &str = "YymdHMSIjfuwCUWGgV";

/// Whether the call formats a `Datetime` with a format of digits alone. Such a format holds digits
/// and directives that write digits. The string that it gives then parses into a numeric dtype.
fn writes_digits_alone(call: &Call) -> bool {
    if !(is(call, "Expr.dt.to_string") || is(call, "Expr.dt.strftime")) {
        return false;
    }
    let Some(Value::String(format)) = call.argument("format") else {
        return false;
    };
    let mut characters = format.chars();
    let mut written = false;
    while let Some(character) = characters.next() {
        let digits = match character {
            '%' => characters
                .next()
                .is_some_and(|directive| DIRECTIVES_OF_DIGITS.contains(directive)),
            other => other.is_ascii_digit(),
        };
        if !digits {
            return false;
        }
        written = true;
    }
    written
}

/// Whether the call at `at` of `expression`, the aggregate of a pivot, follows the values of a
/// group as formatted digits. A format of digits alone formats them, and the calls between keep
/// each value. The string then parses into a numeric dtype. The sample's string does not.
fn is_a_date_written_as_digits(expression: &Expression, at: usize) -> bool {
    matches!(expression.root(), Root::Call(root) if is(root, "polars.element"))
        && at >= 1
        && keeps_each_value(&expression.methods()[1..at])
        && expression
            .methods()
            .first()
            .is_some_and(writes_digits_alone)
}

/// Whether the call at `at` in `expression`, the aggregate of the pivot `step`, follows only
/// numeric values of the group cast to a string. The values that the pivot reads are numeric
/// columns. The first method casts them to `String` or fills them with a string literal, and any
/// that follow it keep each value as it is. The strings parse into a numeric dtype, which the
/// sample's do not.
fn is_a_string_of_the_numeric_values_of_a_group(
    frames: &Frames,
    step: &Call,
    expression: &Expression,
    at: usize,
) -> bool {
    let Some(Value::Columns(values)) = step.argument("values") else {
        return false;
    };
    matches!(expression.root(), Root::Call(root) if is(root, "polars.element"))
        && at >= 1
        // What stands between keeps each value as it is and takes none away.
        && keeps_each_value(&expression.methods()[1..at])
        && expression.methods().first().is_some_and(|first| {
            // A cast to `String`, or a fill with a string literal, which gives numeric values the
            // dtype `String`.
            (is(first, "Expr.cast")
                && matches!(first.argument("dtype"), Some(Value::Dtype(dtype))
                    if dtype.to_string() == "String"))
                || is_a_fill_with_a_string(first)
        })
        && !values.is_empty()
        && values.iter().all(|name| {
            frames
                .dtype_of(name)
                .is_some_and(polars::prelude::DataType::is_primitive_numeric)
        })
}

/// Whether `call` fills with a string literal, which gives the dtype `String` to what it fills.
fn is_a_fill_with_a_string(call: &Call) -> bool {
    matches!(call.entry_id(), "Expr.fill_null" | "Expr.fill_nan")
        && matches!(call.argument("value"), Some(Value::Expression(value))
        if is_a_string_literal(value))
}

/// Whether the first `upto` methods in `expression`, the aggregate of the pivot `step`, follow
/// columns that are all of the dtype Null and leave nulls. Each of those methods must compare the
/// values, do arithmetic with them, cast them, pick one of them or order them. The call at `upto`
/// is then given nulls, where the tables measured the values of a column that holds some.
fn leaves_nulls_of_a_column_of_nulls(
    frames: &Frames,
    step: &Call,
    expression: &Expression,
    upto: usize,
) -> bool {
    let Some(Value::Columns(values)) = step.argument("values") else {
        return false;
    };
    matches!(expression.root(), Root::Call(root) if is(root, "polars.element"))
        && upto > 0
        && !values.is_empty()
        && values.iter().all(|name| {
            frames
                .dtype_of(name)
                .is_some_and(|dtype| *dtype == polars::prelude::DataType::Null)
        })
        && expression.methods()[..upto].iter().all(|method| {
            let id = method.entry_id();
            // A comparison or an arithmetic leaves a null for each null, and a call that picks
            // one of the values or orders them leaves nothing else.
            carries_nulls(id)
                || matches!(
                    id,
                    "Expr.cast"
                        | "Expr.first"
                        | "Expr.last"
                        | "Expr.min"
                        | "Expr.max"
                        | "Expr.reverse"
                        | "Expr.sort"
                )
        })
}

/// Whether `call` is a comparison or an arithmetic given the null literal, which is a null in each
/// row, whatever the rows hold.
fn compares_with_a_null(call: &Call) -> bool {
    carries_nulls(call.entry_id())
        && operands(call)
            .into_iter()
            .any(|(_, operand)| is_the_null_literal_without_dtype(operand))
}

/// Whether a method of `expression`, which is at `location`, before the call at `at` is a bitwise
/// call given the null literal. The call follows integers, as the tables say. A bitwise call of an
/// integer with a null is a null in each row. A bitwise call of a `Boolean` is not, because a null
/// with a true is a true.
fn gives_a_null_of_integers(
    prediction: &Prediction,
    expression: &Expression,
    location: &Location,
    at: usize,
) -> bool {
    expression.methods()[..at]
        .iter()
        .enumerate()
        .any(|(method, call)| {
            is_a_bitwise_call(call)
                && operands(call)
                    .into_iter()
                    .any(|(_, operand)| is_the_null_literal_without_dtype(operand))
                && class_after(prediction, location, method)
                    .is_some_and(|class| polars_example_dtype(class).is_integer())
        })
}

/// Whether `expression` is the null literal and no more.
fn is_the_null_literal_without_dtype(expression: &Expression) -> bool {
    expression.methods().is_empty()
        && matches!(expression.root(), Root::Call(root)
            if is(root, "polars.lit") && matches!(root.argument("value"), Some(Value::Boolean(None))))
}

/// Whether `call` is `and`, `or` or `xor`.
fn is_a_bitwise_call(call: &Call) -> bool {
    matches!(call.entry_id(), "Expr.and_" | "Expr.or_" | "Expr.xor")
}

/// What the tables say the expression at `location` is after its first `done` methods: its root
/// for a `done` of 0.
fn class_after(
    prediction: &Prediction,
    location: &Location,
    done: usize,
) -> Option<Representative> {
    let traced = prediction
        .expressions
        .iter()
        .find(|traced| traced.location == *location)?;
    match done.checked_sub(1) {
        None => traced.root,
        Some(last) => traced.methods.get(last).copied().flatten(),
    }
}

/// Whether the tables give the whole of `expression`, at `location`, the dtype Null.
fn is_a_null(prediction: &Prediction, expression: &Expression, location: &Location) -> bool {
    class_after(prediction, location, expression.methods().len()) == Some(Representative::Null)
}

/// Where a null goes along an expression, as the tables give the dtypes and Polars treats a null
/// operand of a bitwise call. There are two answers for each method. One is whether it is a bitwise
/// call with a null operand, the value it follows or one it is given. The other is whether what the
/// expression is after it has the dtype Null where the tables give a `Boolean`.
///
/// An `and` with a null on either side is a null, and goes on being one through the `and` and the
/// `or` of another null after it; an `or` of nulls is one; an `xor` of a `Boolean` and a null is a
/// `Boolean`, and the tables refuse an `or` or an `xor` of a receiver that is a null. Any other
/// call gives what the tables say. A filter's predicate takes the dtype Null through it, and a
/// negation reaches the null through the calls it is pushed through.
struct NullsAlong {
    bitwise_on_a_null: Vec<bool>,
    is_null_after: Vec<bool>,
}

fn nulls_along(
    prediction: &Prediction,
    expression: &Expression,
    location: &Location,
) -> NullsAlong {
    let null = Some(Representative::Null);
    let mut is_null = class_after(prediction, location, 0) == null;
    let mut along = NullsAlong {
        bitwise_on_a_null: Vec::new(),
        is_null_after: Vec::new(),
    };
    for (at, method) in expression.methods().iter().enumerate() {
        let operands: Vec<bool> =
            located_operands(method, &location.clone().then(Segment::Method(at)))
                .into_iter()
                .map(|(_, held_at, operand)| is_a_null(prediction, operand, &held_at))
                .collect();
        let bitwise_on_a_null = is_a_bitwise_call(method) && (is_null || operands.contains(&true));
        is_null = match method.entry_id() {
            "Expr.and_" => bitwise_on_a_null,
            "Expr.or_" => is_null && operands.iter().all(|null| *null),
            "Expr.xor" => false,
            _ => class_after(prediction, location, at + 1) == null,
        };
        along.bitwise_on_a_null.push(bitwise_on_a_null);
        along.is_null_after.push(is_null);
    }
    along
}

/// Every expression inside `expression`, which is at `location`, itself first, and where each is.
fn expressions_inside<'a>(
    expression: &'a Expression,
    location: &Location,
    found: &mut Vec<(Location, &'a Expression)>,
) {
    found.push((location.clone(), expression));
    let root = match expression.root() {
        Root::Call(call) => Some((call, location.clone().then(Segment::Root))),
        Root::Input(_) | Root::Hole => None,
    };
    let methods = expression
        .methods()
        .iter()
        .enumerate()
        .map(|(at, method)| (method, location.clone().then(Segment::Method(at))));
    for (call, call_at) in root.into_iter().chain(methods) {
        for (_, held_at, inside) in located_operands(call, &call_at) {
            expressions_inside(inside, &held_at, found);
        }
    }
}

/// Whether an expression has a `not` after a run of `and` and `or`, any call of which has a null
/// operand, at any depth. The negation is pushed through the run and reaches the null wherever it
/// is in it. Another call ends the run.
fn negates_a_bitwise_call_on_a_null(
    prediction: &Prediction,
    expression: &Expression,
    location: &Location,
) -> bool {
    let mut inside = Vec::new();
    expressions_inside(expression, location, &mut inside);
    let combines = |method: &Call| is(method, "Expr.and_") || is(method, "Expr.or_");
    inside.into_iter().any(|(at, inside)| {
        let along = nulls_along(prediction, inside, &at);
        let methods = inside.methods();
        (0..methods.len()).any(|negation| {
            is(&methods[negation], "Expr.not_")
                && (0..negation)
                    .rev()
                    .take_while(|method| combines(&methods[*method]))
                    .any(|method| along.bitwise_on_a_null[method])
        })
    })
}

/// Whether Polars gives a filter's predicate the dtype Null where the tables give a `Boolean`: it
/// ends in a bitwise call that a null has reached, which [`nulls_along`] follows.
fn gives_a_predicate_the_dtype_null(
    prediction: &Prediction,
    predicate: &Expression,
    location: &Location,
) -> bool {
    let along = nulls_along(prediction, predicate, location);
    predicate.methods().last().is_some_and(is_a_bitwise_call)
        && along.is_null_after.last().copied().unwrap_or(false)
}

/// Whether `call` is a negative numeric literal, as written or as it casts to its dtype.
fn is_a_negative_integer(call: &Call) -> bool {
    if !is(call, "polars.lit") {
        return false;
    }
    if let Some(Value::Integer(number)) = call.argument("value") {
        return *number < 0;
    }
    // A float or a string given a dtype is the numeric value that it casts to.
    cast_of_a_literal(call)
        .and_then(Result::ok)
        .and_then(|cast| cast.get(0).ok()?.try_extract::<f64>().ok())
        .is_some_and(|number| number < 0.0)
}

/// The integer a literal holds, as written or as it casts to its dtype.
fn integer_of(call: &Call) -> Option<i64> {
    if !is(call, "polars.lit") {
        return None;
    }
    if let Some(Value::Integer(number)) = call.argument("value") {
        return Some(*number);
    }
    cast_of_a_literal(call)
        .and_then(Result::ok)
        .and_then(|cast| cast.get(0).ok()?.try_extract::<i64>().ok())
}

/// What Polars says of a negative count of `top_k` or `bottom_k` that follows a plain column.
const AN_INVALID_COUNT: &str = "invalid value of 'k' in top_k: ";

/// The value that a refusal of a count names. A failed cast to `u32` names it in brackets. An
/// invalid value of `k` names it in parentheses, and it is negative.
fn count_named(reason: &str) -> Option<i64> {
    let between = |open: char, close: char| -> Option<i64> {
        let root = reason.rfind(open)? + 1;
        let end = root + reason[root..].find(close)?;
        reason[root..end].trim().parse().ok()
    };
    if reason.starts_with(AN_INVALID_COUNT) {
        between('(', ')').filter(|count| *count < 0)
    } else if reason.starts_with("conversion from `") && reason.contains("` to `u32` failed") {
        between('[', ']')
    } else {
        None
    }
}

/// The parameters of `call` that Polars reads as an index of 32 bits, where `call` is a `top_k`
/// or a `bottom_k`, which keep `k` values, or a list's `gather_every`, which takes every `n`th
/// from an `offset`.
fn index_parameters(call: &Call) -> &'static [&'static str] {
    match call.entry_id() {
        "Expr.top_k" | "Expr.bottom_k" => &["k"],
        "Expr.list.gather_every" => &["n", "offset"],
        _ => &[],
    }
}

/// The parameters of `call` that are given the literal count `named`, negative or beyond an index
/// of 32 bits.
fn parameters_given_the_count(call: &Call, named: i64) -> Vec<&'static str> {
    if !(named < 0 || named > i64::from(u32::MAX)) {
        return Vec::new();
    }
    index_parameters(call)
        .iter()
        .copied()
        .filter(|parameter| {
            matches!(call.argument(parameter), Some(Value::Expression(count))
            if count.methods().is_empty()
                && matches!(count.root(), Root::Call(literal) if integer_of(literal) == Some(named)))
        })
        .collect()
}

/// Whether `call` is a `top_k`, a `bottom_k` or a list's `gather_every` whose count is the literal
/// `named`, negative or beyond an index of 32 bits.
fn is_a_count_no_index_holds(call: &Call, named: i64) -> bool {
    !parameters_given_the_count(call, named).is_empty()
}

/// Whether Polars still refuses the same value at the same stage after each matching count is 1.
fn refused_with_valid_index_counts(case: &Case, named: i64, refusal: &Refusal) -> Option<bool> {
    let control = case_changed(case, &|call| {
        let counts = parameters_given_the_count(call, named);
        if counts.is_empty() {
            return None;
        }
        let one = the_integer_one()?;
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                let value = if counts.contains(&given.parameter()) {
                    Value::Expression(one.clone())
                } else {
                    given.value().clone()
                };
                (given.parameter(), value)
            })
            .collect();
        checked_call(entry_of(call), given).ok()
    });
    changed(control, case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|again| {
                count_named(&again.reason) == Some(named)
                    && is_the_same_objection(
                        Some(&refusal.stage),
                        &refusal.reason,
                        Some(&again.stage),
                        &again.reason,
                    )
            })
        })
    })
}

/// Whether `call` is an integer literal past the largest of an unsigned integer of 32 bits.
fn is_an_integer_beyond_32_bits(call: &Call) -> bool {
    is(call, "polars.lit")
        && matches!(call.argument("value"), Some(Value::Integer(number)) if *number > i64::from(u32::MAX))
}

/// Whether `call` is a `to_integer` given a base that reads a column, which holds a value for each
/// row and may hold one that is no base, where a base given as a literal is a value the walk could
/// read.
fn is_a_base_read_from_the_rows(call: &Call) -> bool {
    is(call, "Expr.str.to_integer")
        && matches!(call.argument("base"), Some(Value::Expression(base))
            if any_call(base, &|inner| is(inner, "polars.col")))
}

/// Whether Polars still refuses the same objection at the same stage after a change of base. Each
/// `to_integer` base that reads a column is made `10`, the base the tables measured. This is the
/// control of a base that is no base. Polars refuses a non-numeric string for the objection
/// whatever the base is. `None` where the case holds no such base to change.
fn refused_with_a_base_of_ten(case: &Case, refusal: &Refusal) -> Option<bool> {
    let control = case_changed(case, &|call| {
        if !is_a_base_read_from_the_rows(call) {
            return None;
        }
        let ten = an_integer(10)?;
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                let value = if given.parameter() == "base" {
                    Value::Expression(ten.clone())
                } else {
                    given.value().clone()
                };
                (given.parameter(), value)
            })
            .collect();
        checked_call(entry_of(call), given).ok()
    });
    changed(control, case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|again| {
                is_the_same_objection(
                    Some(&refusal.stage),
                    &refusal.reason,
                    Some(&again.stage),
                    &again.reason,
                )
            })
        })
    })
}

/// Whether `call` is a `pow` whose exponent holds a value that may be negative or past 32 bits.
/// Such a value is a negative integer literal or one past 32 bits. It can also be a call that can
/// make the values of a column negative, as the sample's own values are not.
fn is_a_power_that_may_be_given_a_negative_value(call: &Call) -> bool {
    is(call, "Expr.pow")
        && matches!(call.argument("exponent"), Some(Value::Expression(exponent))
        if any_call(exponent, &|inner| {
            is_a_negative_integer(inner)
                || is_an_integer_beyond_32_bits(inner)
                || matches!(
                    inner.entry_id(),
                    "Expr.sub" | "Expr.neg" | "Expr.not_" | "Expr.diff"
                )
        }))
}

fn has_explode(call: &Call) -> bool {
    is(call, "Expr.over")
        && matches!(call.argument("mapping_strategy"), Some(Value::Choice(word)) if word == "explode")
}

/// The indexes of the methods of `expression` that `found` says yes to.
fn methods_where(expression: &Expression, found: &dyn Fn(&Call) -> bool) -> Vec<usize> {
    expression
        .methods()
        .iter()
        .enumerate()
        .filter(|(_, method)| found(method))
        .map(|(at, _)| at)
        .collect()
}

/// Whether a location reached `holder` where an `explode` changes the rows that it is given. Those
/// are the locations at the window, after it and in the arguments of the later methods.
fn reached_by_an_explode(holder: &Expression, reach: Reach) -> bool {
    methods_where(holder, &has_explode)
        .into_iter()
        .any(|at| match reach {
            Reach::Whole => true,
            Reach::Root => false,
            Reach::Operand(j) => j > at,
            Reach::At(k) => k >= at,
        })
}

/// Whether the first `upto` methods of `expression` give a scalar, and every operand beside them is
/// a scalar too. One case is an aggregate among them with only scalar operands after it. With
/// `literals`, a literal root is another case. A condition whose subexpressions are
/// scalars is the last.
fn is_wholly_scalar(expression: &Expression, upto: usize, literals: bool) -> bool {
    let methods = &expression.methods()[..upto.min(expression.methods().len())];
    if let Some(last) = methods.iter().rposition(is_a_scalar_method) {
        return methods[last + 1..]
            .iter()
            .all(has_scalar_operands_or_replaces);
    }
    match expression.root() {
        Root::Call(root) if is(root, "polars.lit") => {
            literals && methods.iter().all(has_scalar_operands_or_replaces)
        }
        Root::Call(root) if is(root, "polars.when") => {
            has_scalar_operands_or_replaces(root)
                && methods.iter().all(has_scalar_operands_or_replaces)
        }
        _ => false,
    }
}

/// Whether `call` gives no more values than what it follows. What a replacement lists is a table of
/// values. Any other call is given scalars only.
fn has_scalar_operands_or_replaces(call: &Call) -> bool {
    is(call, "Expr.replace")
        || is(call, "Expr.replace_strict")
        || operands(call)
            .into_iter()
            .all(|(_, inside)| is_wholly_scalar(inside, inside.methods().len(), true))
}

/// Whether the first `upto` methods of `expression` give a scalar of one of these origins. The
/// origins are a literal, an aggregate and a function that makes a temporal value of literals
/// alone. That value is a `Date`, a `Time`, a `Datetime` or a `Duration`. The expression is
/// [`is_wholly_scalar`], or its root is such a function and no later call gives more values.
fn gives_a_scalar_of_literals(expression: &Expression, upto: usize) -> bool {
    let methods = &expression.methods()[..upto.min(expression.methods().len())];
    is_wholly_scalar(expression, upto, true)
        || (matches!(expression.root(), Root::Call(root) if is_a_value_of_literals_alone(root))
            && methods.iter().all(has_scalar_operands_or_replaces))
}

/// The root functions that give a scalar of what they are given, which a column does not stand in
/// for. They are the literal and the functions that make a `Date`, a `Time`, a `Datetime` or a
/// `Duration`. One more makes a `Datetime` from a count since the Unix epoch. Others make a struct
/// of values, give running sums, take the first value that is not null or join strings. Still
/// others give the least, the greatest, the sum or the mean of values. Some say whether all or any
/// of the values are true. Some read two values together, as an angle, a correlation, a covariance
/// or their rolling forms do. Some gather values into a list, an array or a string, or give the
/// index that the one row of them takes. One counts the business days between two dates, which is a
/// scalar where each date is, as the unit boundaries between two values are. The ranges for each
/// row give one list of a row of literals. The last counts the rows, which is a scalar of any
/// table. A function is no value of literals alone until it is named here; the catalogue's
/// functions are checked against this list, so that a new one is decided when it is added and not
/// excused for what it gives many values of.
const FUNCTIONS_OF_LITERALS: [&str; 34] = [
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.arctan2",
    "polars.arg_sort_by",
    "polars.business_day_count",
    "polars.coalesce",
    "polars.concat_arr",
    "polars.concat_list",
    "polars.concat_str",
    "polars.corr",
    "polars.cov",
    "polars.cum_sum_horizontal",
    "polars.date",
    "polars.date_diff",
    "polars.date_ranges",
    "polars.datetime",
    "polars.datetime_ranges",
    "polars.duration",
    "polars.format",
    "polars.from_epoch",
    "polars.int_ranges",
    "polars.len",
    "polars.linear_spaces",
    "polars.list",
    "polars.lit",
    "polars.max_horizontal",
    "polars.mean_horizontal",
    "polars.min_horizontal",
    "polars.rolling_corr",
    "polars.rolling_cov",
    "polars.struct",
    "polars.sum_horizontal",
    "polars.time",
    "polars.time_ranges",
];

/// Whether `root` makes a scalar of literals alone: one of the
/// [`FUNCTIONS_OF_LITERALS`] that is given no column and no group's values.
fn is_a_value_of_literals_alone(root: &Call) -> bool {
    FUNCTIONS_OF_LITERALS.contains(&root.entry_id())
        && !operands(root).into_iter().any(|(_, operand)| {
            any_call(operand, &|call| {
                is(call, "polars.col") || is(call, "polars.element")
            })
        })
}

/// Where a location is in an expression that holds it. It is in the root, in the arguments of a
/// method, at a call or at the whole expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    Whole,
    Root,
    /// Inside the arguments of the method.
    Operand(usize),
    /// At the call of the method itself.
    At(usize),
}

/// Where a location is in the document: the expression a position of the step holds that it is
/// inside, and the expression and the call it is at.
struct Locus<'a> {
    /// The expression the step holds, outermost.
    top: Option<&'a Expression>,
    /// The expression that holds the call, innermost.
    expression: Option<&'a Expression>,
    /// The method the location is at, `None` for the root.
    index: Option<usize>,
    call: Option<&'a Call>,
    /// Every expression the location is inside, outermost first.
    inside: Vec<&'a Expression>,
    /// How the location reaches each of them, in the same order.
    reach: Vec<Reach>,
    /// Where each of them is, in the same order.
    locations: Vec<Location>,
}

enum Entered<'a> {
    Call(&'a Call),
    Value(&'a Value),
    Expression(&'a Expression),
}

/// Whether the call at `location` is one that the tables judge by its values apart, each beside a
/// companion that stands for the others: a replacement, an interval, a test of closeness and a
/// replacement of the components of a date, which they judge by what it follows and by what it is
/// given. Polars refuses the call for any of them, so what it says of the subexpression is not the
/// reason the tables gave for the first they refused.
pub fn judges_its_values_apart(case: &Case, location: &Location) -> bool {
    locate(case, location).call.is_some_and(|call| {
        matches!(
            call.entry_id(),
            "Expr.replace"
                | "Expr.replace_strict"
                | "Expr.is_between"
                | "Expr.is_close"
                | "Expr.dt.replace"
        )
    })
}

/// Follows `location` through the document.
fn locate<'a>(case: &'a Case, location: &Location) -> Locus<'a> {
    let mut locus = Locus {
        top: None,
        expression: None,
        index: None,
        call: None,
        inside: Vec::new(),
        reach: Vec::new(),
        locations: Vec::new(),
    };
    let mut node = Entered::Call(case.document.steps()[0].call());
    let mut here = Location::of_step(0, Some(case.document.steps()[0].id().clone()));
    for segment in location.path() {
        here = here.then(segment.clone());
        let value = match (&node, segment) {
            (Entered::Call(call), Segment::Parameter(name)) => call.argument(name),
            (Entered::Value(Value::List(items)), Segment::Item(at)) => items.get(*at),
            // A call that follows the step's own, as the calls after `group_by` do.
            (Entered::Call(_), Segment::Method(at))
                if locus.locations.is_empty() && locus.top.is_none() =>
            {
                node = match case.document.steps()[0].methods().get(*at) {
                    Some(call) => Entered::Call(call),
                    None => return locus,
                };
                continue;
            }
            (Entered::Value(Value::Pairs(pairs)), Segment::Key(at)) => {
                pairs.get(*at).map(|(key, _)| key)
            }
            (Entered::Value(Value::Pairs(pairs)), Segment::Value(at)) => {
                pairs.get(*at).map(|(_, entry)| entry)
            }
            (Entered::Expression(expression), Segment::Root) => {
                locus.expression = Some(expression);
                locus.index = None;
                if let Some(last) = locus.reach.last_mut() {
                    *last = Reach::Root;
                }
                node = match expression.root() {
                    Root::Call(call) => Entered::Call(call),
                    Root::Input(_) | Root::Hole => return locus,
                };
                continue;
            }
            (Entered::Expression(expression), Segment::Method(at)) => {
                locus.expression = Some(expression);
                locus.index = Some(*at);
                if let Some(last) = locus.reach.last_mut() {
                    *last = Reach::Operand(*at);
                }
                node = match expression.methods().get(*at) {
                    Some(call) => Entered::Call(call),
                    None => return locus,
                };
                continue;
            }
            _ => return locus,
        };
        node = match value {
            Some(Value::Expression(expression)) => {
                locus.top.get_or_insert(expression);
                locus.inside.push(expression);
                locus.reach.push(Reach::Whole);
                locus.locations.push(here.clone());
                // Which call of this expression the location is at is not known until the way says;
                // it is not the method of the expression that holds this one.
                locus.index = None;
                Entered::Expression(expression)
            }
            Some(other) => Entered::Value(other),
            None => return locus,
        };
    }
    // The path ends at a call: the innermost expression is reached at it.
    if let (Entered::Call(_), Some(Reach::Operand(at)), Some(last)) =
        (&node, locus.reach.last().copied(), locus.reach.last_mut())
    {
        *last = Reach::At(at);
    }
    match node {
        Entered::Call(call) => locus.call = Some(call),
        Entered::Expression(expression) => locus.expression = Some(expression),
        Entered::Value(_) => {}
    }
    locus
}

/// Which way a case disagrees.
enum Disagreement<'a> {
    /// The tables allow it and Polars refuses it, here.
    PolarsRefuses(&'a Refusal),
    /// The tables refuse it, here, and Polars allows it.
    PolarsAllows(&'a Refused),
    /// A named rule refuses it, here, and Polars allows it.
    RuleRefuses(&'a Refused),
}

fn is_lengths(reason: &str) -> bool {
    reason.contains("lengths don't match")
        || reason.contains("lengths differed")
        || reason.contains("does not match that of the base")
}

fn is_panic(reason: &str) -> bool {
    reason.starts_with("Polars panicked")
}

/// The keys of the step, each with its location: a join's, if `joins`, and the keys of every window
/// in it.
fn keys(case: &Case, joins: bool) -> Vec<(Location, &Expression)> {
    let step = &case.document.steps()[0];
    let origin = Location::of_step(0, Some(step.id().clone()));
    let mut found: Vec<(Location, &Expression)> = Vec::new();
    if joins && is(step.call(), "LazyFrame.join") {
        found.extend(
            located_operands(step.call(), &origin)
                .into_iter()
                .filter(|(parameter, _, _)| ["on", "left_on", "right_on"].contains(parameter))
                .map(|(_, location, key)| (location, key)),
        );
    }
    fn windows<'a>(
        expression: &'a Expression,
        location: &Location,
        found: &mut Vec<(Location, &'a Expression)>,
    ) {
        let roots = match expression.root() {
            Root::Call(call) => Some((call, location.clone().then(Segment::Root))),
            Root::Input(_) | Root::Hole => None,
        };
        let methods = expression
            .methods()
            .iter()
            .enumerate()
            .map(|(at, method)| (method, location.clone().then(Segment::Method(at))));
        for (call, at) in roots.into_iter().chain(methods) {
            let held = located_operands(call, &at);
            if is(call, "Expr.over") {
                found.extend(
                    held.iter()
                        .filter(|(parameter, _, _)| {
                            ["partition_by", "more_exprs", "order_by"].contains(parameter)
                        })
                        .map(|(_, key_at, key)| (key_at.clone(), *key)),
                );
            }
            for (_, inside_at, inside) in held {
                windows(inside, &inside_at, found);
            }
        }
    }
    for (_, held_at, held) in located_operands(step.call(), &origin) {
        windows(held, &held_at, &mut found);
    }
    found
}

/// The integer columns and the integers that each holds. Each entry also says whether the supertype
/// of the column and a `Float32` literal is `Float32`. That is so for the columns of 8 and 16 bits.
/// `UInt128` holds up to what `Int128` does here, and what is above that is told apart.
fn integer_columns() -> [(polars::prelude::DataType, i128, i128, bool); 10] {
    use polars::prelude::DataType as D;
    [
        (D::Int8, i128::from(i8::MIN), i128::from(i8::MAX), true),
        (D::Int16, i128::from(i16::MIN), i128::from(i16::MAX), true),
        (D::Int32, i128::from(i32::MIN), i128::from(i32::MAX), false),
        (D::Int64, i128::from(i64::MIN), i128::from(i64::MAX), false),
        (D::Int128, i128::MIN, i128::MAX, false),
        (D::UInt8, 0, i128::from(u8::MAX), true),
        (D::UInt16, 0, i128::from(u16::MAX), true),
        (D::UInt32, 0, i128::from(u32::MAX), false),
        (D::UInt64, 0, i128::from(u64::MAX), false),
        (D::UInt128, 0, i128::MAX, false),
    ]
}

/// Whether Polars decides a comparison of missing values with the literal `root` for a column of
/// some integer dtype, while it coerces the types, for no value of the column is the literal: the
/// set that the walk leaves undecided where what is compared is a scalar, written again from the
/// coercion in Polars 2.2.0 and not from the walk.
///
/// A literal given a dtype is its value cast to it, which Polars makes and the harness asks by
/// selecting the literal on the sample, so the dtype and the value are the ones that run: the cast
/// of a string or of a float is no reading of the written value. A float is decided where it casts
/// exactly, below 2^24 for 32 bit floats beside the 8 and 16 bit columns and below 2^53 for the
/// rest, and has a fractional part or is an integer the column cannot hold. An integer is decided
/// for the columns that cannot hold it, but for none of `UInt128` and not for the column of its own
/// dtype, and one above what `Int128` holds, which only a literal of `UInt128` is, for the unsigned
/// columns of 8 to 64 bits. Any other dtype is kept.
fn is_decided_for_a_column(frames: &Frames, root: &Call) -> bool {
    use polars::prelude::{AnyValue, DataType as D};
    if !is(root, "polars.lit") {
        return false;
    }
    let float_is_decided = |value: f64, narrow: bool| {
        integer_columns()
            .iter()
            .any(|(_, lowest, highest, supertype_is_f32)| {
                let exact_below = if narrow && *supertype_is_f32 {
                    2f64.powi(24)
                } else {
                    2f64.powi(53)
                };
                value.is_finite()
                    && value.abs() < exact_below
                    && (value.fract() != 0.0
                        || !(*lowest..=*highest).contains(&(value.floor() as i128)))
            })
    };
    let Some(dtype) = root.argument("dtype") else {
        return match root.argument("value") {
            Some(Value::Integer(number)) => {
                integer_columns()
                    .iter()
                    .any(|(column, lowest, highest, _)| {
                        *column != D::UInt128
                            && !(*lowest..=*highest).contains(&i128::from(*number))
                    })
            }
            Some(Value::Float(number)) => float_is_decided(*number, false),
            _ => false,
        };
    };
    if !matches!(dtype, Value::Dtype(_)) {
        return false;
    }
    let (Some(select), Ok(id)) = (dageist_catalog::entry("LazyFrame.select"), StepId::new("s"))
    else {
        return false;
    };
    let Ok(literal) = checked_expression(Root::Call(root.clone()), Vec::new()) else {
        return false;
    };
    let Ok(call) = checked_call(
        select,
        vec![(
            "named_exprs",
            Value::Pairs(vec![(
                Value::Columns(vec!["out".to_owned()]),
                Value::Expression(literal),
            )]),
        )],
    ) else {
        return false;
    };
    let Ok(step) = Step::new(id, call) else {
        return false;
    };
    let Ok(document) = Document::new(vec![step]) else {
        return false;
    };
    let Some(rows) = asked::first_rows(&document, frames) else {
        return false;
    };
    let Some(cell) = rows.columns().first().and_then(|column| column.get(0).ok()) else {
        return false;
    };
    match cell {
        AnyValue::Float64(value) => float_is_decided(value, false),
        AnyValue::Float32(value) => float_is_decided(f64::from(value), true),
        value => {
            let held = value.dtype();
            let number: Option<Result<i128, ()>> = match value {
                AnyValue::Int8(n) => Some(Ok(i128::from(n))),
                AnyValue::Int16(n) => Some(Ok(i128::from(n))),
                AnyValue::Int32(n) => Some(Ok(i128::from(n))),
                AnyValue::Int64(n) => Some(Ok(i128::from(n))),
                AnyValue::Int128(n) => Some(Ok(n)),
                AnyValue::UInt8(n) => Some(Ok(i128::from(n))),
                AnyValue::UInt16(n) => Some(Ok(i128::from(n))),
                AnyValue::UInt32(n) => Some(Ok(i128::from(n))),
                AnyValue::UInt64(n) => Some(Ok(i128::from(n))),
                AnyValue::UInt128(n) => Some(i128::try_from(n).map_err(|_| ())),
                _ => None,
            };
            match number {
                None => false,
                // Above what `Int128` holds, which only a literal of `UInt128` is.
                Some(Err(())) => true,
                Some(Ok(number)) => integer_columns()
                    .iter()
                    .any(|(column, lowest, highest, _)| {
                        *column != held
                            && *column != D::UInt128
                            && !(*lowest..=*highest).contains(&number)
                    }),
            }
        }
    }
}

/// Whether a key holds, at any depth, a comparison with a null literal: one that
/// is given it, or one that follows it.
fn holds_a_null_comparison(key: &Expression, frames: &Frames) -> bool {
    let comparisons = [
        "Expr.eq", "Expr.ne", "Expr.gt", "Expr.ge", "Expr.lt", "Expr.le",
    ];
    let is_null = |expression: &Expression| {
        expression.methods().is_empty()
            && matches!(expression.root(), Root::Call(root)
                if is(root, "polars.lit") && matches!(root.argument("value"), Some(Value::Boolean(None))))
    };
    // A negative integer can bound an interval of unsigned values, such as counts. Polars decides
    // such an interval at once and folds it. The document does not decide it.
    let is_below_zero = |expression: &Expression| {
        expression.methods().is_empty()
            && matches!(expression.root(), Root::Call(root)
                if is(root, "polars.lit") && matches!(root.argument("value"), Some(Value::Integer(number)) if *number < 0))
    };
    // A literal that Polars decides a comparison of missing values with, for a column of some
    // integer dtype, while it coerces the types, as it decides a comparison with a null: a float
    // with a fractional part, or an integer that the dtype cannot hold, as the literal is cast to
    // its dtype and rounded by Polars. Which literals those are is `is_decided_for_a_column`'s.
    let is_decided_for_some_column = |root: &Call| is_decided_for_a_column(frames, root);
    let is_such_a_literal_alone = |expression: &Expression| {
        expression.methods().is_empty()
            && matches!(expression.root(), Root::Call(root) if is_decided_for_some_column(root))
    };
    let compares = |expression: &Expression| {
        let null_root = matches!(expression.root(), Root::Call(root)
            if is(root, "polars.lit") && matches!(root.argument("value"), Some(Value::Boolean(None))));
        let decided_literal_root =
            matches!(expression.root(), Root::Call(root) if is_decided_for_some_column(root));
        expression.methods().iter().enumerate().any(|(at, method)| {
            let id = method.entry_id();
            // `is_between` compares each of its bounds with what it follows, so a bound that is
            // a null is a comparison with one, and a null it follows is not.
            // Casts after the null literal leave a null, which a comparison that follows them
            // folds for the dtype Null and not always for another, which the document does not
            // decide.
            (comparisons.contains(&id)
                && null_root
                && expression.methods()[..at]
                    .iter()
                    .all(|before| is(before, "Expr.cast")))
                || ((comparisons.contains(&id) || id == "Expr.is_between")
                    && operands(method)
                        .into_iter()
                        .any(|(_, operand)| is_null(operand)))
                || (id == "Expr.is_between"
                    && operands(method)
                        .into_iter()
                        .any(|(_, operand)| is_below_zero(operand)))
                // Where what is compared is a value for each row, the rule decides it by the dtype
                // of the column, so only what is a scalar is left here: the dtype of an aggregate
                // decides whether Polars keeps the comparison, and the rule does not follow it.
                || (matches!(id, "Expr.eq_missing" | "Expr.ne_missing")
                    && ((is_wholly_scalar(expression, at, true)
                        && operands(method)
                            .into_iter()
                            .any(|(_, operand)| is_such_a_literal_alone(operand)))
                        || (decided_literal_root
                            && at == 0
                            && operands(method).into_iter().any(|(name, operand)| {
                                name == "other"
                                    && is_wholly_scalar(operand, operand.methods().len(), true)
                            }))))
        })
    };
    fn walk(expression: &Expression, compares: &dyn Fn(&Expression) -> bool) -> bool {
        let calls = std::iter::once(expression.root())
            .filter_map(|root| match root {
                Root::Call(call) => Some(call),
                Root::Input(_) | Root::Hole => None,
            })
            .chain(expression.methods());
        compares(expression)
            || calls.into_iter().any(|call| {
                operands(call)
                    .into_iter()
                    .any(|(_, inside)| walk(inside, compares))
            })
    }
    walk(key, &compares)
}

/// Whether an `over` has, before it in its expression, another window.
fn window_over_a_window(expression: &Expression) -> bool {
    let calls: Vec<&Call> = std::iter::once(expression.root())
        .filter_map(|root| match root {
            Root::Call(call) => Some(call),
            Root::Input(_) | Root::Hole => None,
        })
        .chain(expression.methods())
        .collect();
    let windowed = |call: &Call| {
        is(call, "Expr.over")
            || operands(call)
                .into_iter()
                .any(|(_, inside)| any_call(inside, &|inner| is(inner, "Expr.over")))
    };
    let own = calls.iter().enumerate().any(|(at, call)| {
        is(call, "Expr.over") && calls[..at].iter().any(|before| windowed(before))
    });
    own || calls.iter().any(|call| {
        operands(call)
            .into_iter()
            .any(|(_, inside)| window_over_a_window(inside))
    })
}

/// Whether a refusal by Polars has no location inside the step: it refused the rows or panicked, or
/// refused the step as a whole.
fn has_no_location(refusal: &Refusal) -> bool {
    refusal
        .location
        .as_ref()
        .is_none_or(|location| location.path().is_empty())
}

/// The rows of the sample tables the tables were measured on and the target
/// runs cases on.
const SAMPLE_ROWS: usize = 3;

/// What a row of the values an expression gives holds, as far as the sample says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Null,
    Value,
    /// Not known to be either.
    Unknown,
}

/// What a call of an expression does to the rows it is given: the number of rows, where each goes
/// and which hold a null.
enum Effect {
    /// Each row stays where it is, null where it was null and a value where it was one:
    /// a running sum or maximum, and a component of a date.
    Keeps,
    /// Each row is a value, whatever it was.
    Values,
    /// The rows keep their indices, and what they hold is not known: a comparison, a subtraction or
    /// a window. The number of rows stays too. Where an aggregate leaves one row, the call gives it
    /// to each of the sample's rows. Its other operand may be a column of them.
    Blurs,
    /// What it gives is not known of the rows at all: another number of rows, or another order.
    Lost,
}

fn effect(call: &Call) -> Effect {
    match call.entry_id() {
        "Expr.cum_sum"
        | "Expr.cum_max"
        | "Expr.abs"
        | "Expr.neg"
        | "Expr.not_"
        | "Expr.dt.date"
        | "Expr.dt.month_start"
        | "Expr.dt.time"
        | "Expr.dt.total_days" => Effect::Keeps,
        "Expr.is_null" | "Expr.is_not_null" | "Expr.cum_count" => Effect::Values,
        "Expr.eq"
        | "Expr.ne"
        | "Expr.gt"
        | "Expr.ge"
        | "Expr.lt"
        | "Expr.le"
        | "Expr.add"
        | "Expr.and_"
        | "Expr.floordiv"
        | "Expr.mod"
        | "Expr.mul"
        | "Expr.or_"
        | "Expr.pow"
        | "Expr.sub"
        | "Expr.truediv"
        | "Expr.xor"
        | "Expr.dt.offset_by"
        | "When.then"
        | "Then.otherwise"
        | "Then.when"
        | "ChainedWhen.then"
        | "ChainedThen.otherwise" => Effect::Blurs,
        "Expr.over" if !has_explode(call) => Effect::Blurs,
        _ => Effect::Lost,
    }
}

/// The rows a shift moves, `n` of them: positive down, negative up. `n` is 1 when it is not given,
/// and not known when it is not written as an integer.
fn shift_amount(method: &Call) -> Option<i64> {
    match method.argument("n") {
        None => Some(1),
        Some(Value::Expression(n)) if n.methods().is_empty() => match n.root() {
            Root::Call(root) if is(root, "polars.lit") => match root.argument("value") {
                Some(Value::Integer(rows)) => Some(*rows),
                _ => None,
            },
            _ => None,
        },
        Some(_) => None,
    }
}

/// What the rows a shift moves in hold: the `fill_value`, a value where it is a
/// literal of one, a null where it is the null literal, and nothing known where it
/// is another expression; null when it is not given.
fn filled_with(method: &Call) -> Cell {
    match method.argument("fill_value") {
        None => Cell::Null,
        Some(Value::Expression(fill)) if fill.methods().is_empty() => match fill.root() {
            Root::Call(root) if is(root, "polars.lit") => match root.argument("value") {
                Some(Value::Boolean(None)) => Cell::Null,
                Some(_) => Cell::Value,
                None => Cell::Unknown,
            },
            _ => Cell::Unknown,
        },
        Some(_) => Cell::Unknown,
    }
}

/// `rows` after the shift `method`: each moves by `n`, and the rows left empty hold
/// what it fills them with.
fn shifted(rows: &[Cell], method: &Call) -> Option<Vec<Cell>> {
    let n = shift_amount(method)?;
    let (fill, count) = (filled_with(method), rows.len());
    let moved = usize::try_from(n.unsigned_abs()).unwrap_or(usize::MAX);
    Some(
        (0..count)
            .map(|row| {
                let from = if n >= 0 {
                    row.checked_sub(moved)
                } else {
                    row.checked_add(moved).filter(|from| *from < count)
                };
                from.map_or(fill, |from| rows[from])
            })
            .collect(),
    )
}

/// The one row that the first or last of `rows` is: the row itself, or with
/// `skipping`, the first or last that is not null.
fn picked(rows: &[Cell], skipping: bool, from_the_end: bool) -> Cell {
    let mut rows: Vec<Cell> = rows.to_vec();
    if from_the_end {
        rows.reverse();
    }
    if !skipping {
        return rows.first().copied().unwrap_or(Cell::Unknown);
    }
    rows.iter()
        .copied()
        .find(|cell| *cell != Cell::Null)
        .unwrap_or(Cell::Null)
}

/// The rows after the first `upto` methods of `expression`, taken from the sample: what each holds,
/// by what the calls do to it. `None` when what the calls did to the rows is not known.
fn rows_after(
    frames: &Frames,
    expression: &Expression,
    upto: usize,
    receiver: bool,
) -> Option<Vec<Cell>> {
    // An expression whose root is one column of the sample has the rows it holds, a value or a null
    // in each. Any other root has the sample's number of rows, of nothing known.
    let mut rows: Vec<Cell> = if receiver && root_is_a_null_literal(expression) {
        vec![Cell::Null]
    } else if let Some(made) = rows_made(frames, expression) {
        made
    } else if root_is_a_value_literal(expression) {
        // A literal is a scalar, whatever the sample's rows are.
        vec![Cell::Value]
    } else {
        (0..SAMPLE_ROWS)
            .map(|row| {
                root_column(expression)
                    .and_then(|name| frames.holds_a_null_at(name, row))
                    .map_or(
                        Cell::Unknown,
                        |null| {
                            if null { Cell::Null } else { Cell::Value }
                        },
                    )
            })
            .collect()
    };
    for method in &expression.methods()[..upto.min(expression.methods().len())] {
        let skipping = matches!(
            method.argument("ignore_nulls"),
            Some(Value::Boolean(Some(true)))
        );
        rows = match method.entry_id() {
            "Expr.shift" => shifted(&rows, method)?,
            "Expr.first" => vec![picked(&rows, skipping, false)],
            "Expr.last" => vec![picked(&rows, skipping, true)],
            // The smallest and the largest of rows that are all null is null, and
            // of any that holds a value is a value. The sum of rows that are all
            // null is zero for a numeric column and null for a column of `Null`. For this reason,
            // the sum is known only where a row holds a value.
            "Expr.min" | "Expr.max" | "Expr.sum" => {
                let one = if rows.contains(&Cell::Value) {
                    Cell::Value
                } else if rows.contains(&Cell::Unknown) || method.entry_id() == "Expr.sum" {
                    Cell::Unknown
                } else {
                    Cell::Null
                };
                vec![one]
            }
            "Expr.len" => vec![Cell::Value],
            // A drop of the nulls leaves the rows that hold a value. Where every row is null, it
            // leaves an empty column. Like a null, an empty column gives a call no value, so one
            // null stands for it here.
            "Expr.drop_nulls" if !rows.contains(&Cell::Unknown) => {
                let kept: Vec<Cell> = rows
                    .into_iter()
                    .filter(|cell| *cell != Cell::Null)
                    .collect();
                if kept.is_empty() {
                    vec![Cell::Null]
                } else {
                    kept
                }
            }
            // A fill of NaN keeps the null of a row that is one, and gives the value or the row
            // itself to the others; a cast keeps a null too, and gives a null or a value to the
            // others.
            "Expr.fill_nan" | "Expr.cast" => receiver_nulls_stay(frames, &rows, method),
            id if carries_nulls(id) => carried(frames, &rows, method),
            _ => match effect(method) {
                Effect::Keeps => rows,
                Effect::Values => vec![Cell::Value; rows.len()],
                Effect::Blurs => {
                    let count = if rows.len() == 1 {
                        SAMPLE_ROWS
                    } else {
                        rows.len()
                    };
                    vec![Cell::Unknown; count]
                }
                Effect::Lost => return None,
            },
        };
    }
    Some(rows)
}

/// Whether the call `id` gives a null in each row where it is given one, in the
/// rows it follows or in an operand: a comparison and arithmetic do. `and` and `or` do
/// not, for a null with a true is a true. `xor` does, and is left out, which only
/// excuses less. A call that chooses between operands does not either.
fn carries_nulls(id: &str) -> bool {
    matches!(
        id,
        "Expr.eq"
            | "Expr.ne"
            | "Expr.gt"
            | "Expr.ge"
            | "Expr.lt"
            | "Expr.le"
            | "Expr.add"
            | "Expr.sub"
            | "Expr.mul"
            | "Expr.truediv"
            | "Expr.floordiv"
            | "Expr.mod"
            | "Expr.pow"
    )
}

/// The rows of a call that carries nulls, which follows `rows` and is given
/// operands: null where the rows it follows hold a null, or an operand does,
/// and not known elsewhere. An operand of one row is broadcast over each row. An operand of which
/// nothing is known, or of another number of rows, carries nothing.
fn carried(frames: &Frames, rows: &[Cell], method: &Call) -> Vec<Cell> {
    let held: Vec<Vec<Cell>> = operands(method)
        .into_iter()
        .filter_map(|(_, operand)| rows_after(frames, operand, operand.methods().len(), false))
        .collect();
    let count = held
        .iter()
        .map(Vec::len)
        .chain(std::iter::once(rows.len()))
        .max()
        .map_or(SAMPLE_ROWS, |most| most.max(1));
    let nulls_at = |cells: &[Cell], row: usize| match cells {
        [only] => *only == Cell::Null,
        cells => cells.get(row) == Some(&Cell::Null),
    };
    let fits = |cells: &Vec<Cell>| cells.len() == 1 || cells.len() == count;
    (0..count)
        .map(|row| {
            if (rows.len() == 1 || rows.len() == count) && nulls_at(rows, row)
                || held.iter().any(|cells| fits(cells) && nulls_at(cells, row))
            {
                Cell::Null
            } else {
                Cell::Unknown
            }
        })
        .collect()
}

/// Whether the root of the expression is a literal that holds a numeric, string or Boolean value,
/// and not a null.
fn root_is_a_value_literal(expression: &Expression) -> bool {
    matches!(expression.root(), Root::Call(root)
    if is(root, "polars.lit")
        && matches!(
            root.argument("value"),
            Some(Value::Integer(_) | Value::Float(_) | Value::String(_) | Value::Boolean(Some(_)))
        ))
}

/// Whether `expression` is the null literal, which is one null broadcast over every row, with
/// `fill_nan` as its first method. That fill keeps the null of what it follows whatever it is
/// given. Thus the rows are nulls, which are the sample's only where the root is a column of
/// `Null`.
fn root_is_a_null_literal(expression: &Expression) -> bool {
    matches!(expression.root(), Root::Call(root)
        if is(root, "polars.lit") && matches!(root.argument("value"), Some(Value::Boolean(None))))
        && expression
            .methods()
            .first()
            .is_some_and(|method| is(method, "Expr.fill_nan"))
}

/// The rows of a call that keeps the nulls of what it follows, as a fill of NaN and a cast do,
/// and gives another row something not known: a null where `rows` hold one. An operand that is
/// the value it fills with sets the number of rows, and `rows` of one row are broadcast over each.
fn receiver_nulls_stay(frames: &Frames, rows: &[Cell], method: &Call) -> Vec<Cell> {
    let count = operands(method)
        .into_iter()
        .filter_map(|(_, operand)| rows_after(frames, operand, operand.methods().len(), false))
        .map(|held| held.len())
        .chain(std::iter::once(rows.len()))
        .max()
        .map_or(SAMPLE_ROWS, |most| most.max(1));
    (0..count)
        .map(|row| match rows {
            [only] if *only == Cell::Null => Cell::Null,
            rows if rows.len() == count && rows[row] == Cell::Null => Cell::Null,
            _ => Cell::Unknown,
        })
        .collect()
}

/// The rows, where they are known, of an expression whose root is a function that makes a temporal
/// value. Such a function makes a `Date`, a `Time` or a `Datetime` of subexpressions, or a
/// `Datetime` of a count. A row is null where a subexpression is null. The string of a column is
/// not numeric, so a subexpression that is a string column is null in each row. A count since the
/// Unix epoch keeps the nulls of the rows it counts. `None` for any other root, or where a
/// subexpression is not a column or a numeric literal.
fn rows_made(frames: &Frames, expression: &Expression) -> Option<Vec<Cell>> {
    let Root::Call(root) = expression.root() else {
        return None;
    };
    if is(root, "polars.from_epoch") {
        return match root.argument("column") {
            Some(Value::Expression(counted)) => {
                rows_after(frames, counted, counted.methods().len(), false)
            }
            _ => None,
        };
    }
    if !(is(root, "polars.date") || is(root, "polars.time") || is(root, "polars.datetime")) {
        return None;
    }
    let mut rows = vec![Cell::Value; SAMPLE_ROWS];
    for subexpression in DATETIME_COMPONENTS {
        let Some(given) = root.argument(subexpression) else {
            continue;
        };
        let Value::Expression(subexpression) = given else {
            return None;
        };
        let cells: Vec<Cell> = if subexpression.methods().is_empty()
            && matches!(subexpression.root(), Root::Call(call)
                if is(call, "polars.lit")
                    && matches!(call.argument("value"), Some(Value::Integer(_) | Value::Float(_))))
        {
            vec![Cell::Value; SAMPLE_ROWS]
        } else if let Some(name) =
            root_column(subexpression).filter(|_| subexpression.methods().is_empty())
        {
            if matches!(
                frames.dtype_of(name),
                Some(polars::prelude::DataType::String)
            ) {
                vec![Cell::Null; SAMPLE_ROWS]
            } else {
                (0..SAMPLE_ROWS)
                    .map(|row| match frames.holds_a_null_at(name, row) {
                        Some(true) => Cell::Null,
                        Some(false) => Cell::Value,
                        None => Cell::Unknown,
                    })
                    .collect()
            }
        } else {
            vec![Cell::Unknown; SAMPLE_ROWS]
        };
        for (row, cell) in rows.iter_mut().zip(cells) {
            *row = match (*row, cell) {
                (Cell::Null, _) | (_, Cell::Null) => Cell::Null,
                (Cell::Unknown, _) | (_, Cell::Unknown) => Cell::Unknown,
                (Cell::Value, Cell::Value) => Cell::Value,
            };
        }
    }
    Some(rows)
}

/// The name of the column that is the root of `expression`, when its root is one column.
fn root_column(expression: &Expression) -> Option<&str> {
    match expression.root() {
        Root::Call(root) if is(root, "polars.col") => match root.argument("name") {
            Some(Value::Columns(names)) => match names.as_slice() {
                [name] => Some(name),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// Whether the first `upto` methods of `expression`, taken from the sample, leave only nulls. One
/// cause is shifts that move all its rows, in either direction. Another is a row that a shift left
/// null, where a first, last, minimum or maximum then takes it. The last is the scalar that an
/// aggregate leaves, shifted away. `rows_after` follows each call. Each column of the sample holds
/// its values, with a null in the middle or with no null. The rows stay known through a call that
/// is known to keep them, or their nulls, at their indices.
fn leaves_only_nulls(
    frames: &Frames,
    expression: &Expression,
    upto: usize,
    receiver: bool,
) -> bool {
    rows_after(frames, expression, upto, receiver)
        .is_some_and(|rows| !rows.is_empty() && rows.iter().all(|cell| *cell == Cell::Null))
}

/// Whether the root of `expression` is a function that makes a value of literals alone. Such a
/// function makes a value of what it is given, as the ones for a `Date`, a `Datetime` or a
/// `Duration` do. Each operand is independent of columns and of the values of a group.
fn root_is_a_function_of_literals(expression: &Expression) -> bool {
    matches!(expression.root(), Root::Call(root)
    if entry_of(root).applies() == dageist_catalog::Applies::Function
        && !is(root, "polars.col")
        && !is(root, "polars.lit")
        && !is(root, "polars.element")
        && !operands(root).is_empty()
        && !operands(root).into_iter().any(|(_, operand)| {
            any_call(operand, &|call| is(call, "polars.col") || is(call, "polars.element"))
        }))
}

/// Whether the first `upto` methods of `expression`, executed alone in a select on the sample, are
/// cast without a failure: Polars then makes the value and the cast where no group is, so a group's
/// kernels are no cause. A select that Polars refuses is no proof.
fn casts_when_selected(frames: &Frames, expression: &Expression, upto: usize) -> bool {
    let Ok(subexpression) = checked_expression(
        expression.root().clone(),
        expression.methods()[..upto.min(expression.methods().len())].to_vec(),
    ) else {
        return false;
    };
    let (Some(select), Ok(id)) = (dageist_catalog::entry("LazyFrame.select"), StepId::new("s"))
    else {
        return false;
    };
    let Ok(call) = checked_call(
        select,
        vec![(
            "named_exprs",
            Value::Pairs(vec![(
                Value::Columns(vec!["out".to_owned()]),
                Value::Expression(subexpression),
            )]),
        )],
    ) else {
        return false;
    };
    let Ok(step) = Step::new(id.clone(), call) else {
        return false;
    };
    let Ok(document) = Document::new(vec![step]) else {
        return false;
    };
    asked::first_rows(&document, frames).is_some()
}

/// Whether Polars gives a null in each row of the left table for the first `upto` methods of
/// `expression`. They run alone in a select on the sample. The rows that the target follows may be
/// unknown after a call, such as a slice by an offset that is not numeric. Such a call may give
/// only nulls.
fn gives_only_nulls(frames: &Frames, expression: &Expression, upto: usize) -> bool {
    // A null literal is one that Polars folds, whatever the rows hold, which a probe settles: the
    // nulls here are those of the sample's rows.
    // A condition that no row takes gives a null that is no value of the rows. What is in its
    // branches is not evaluated: Polars skips that subexpression, and a probe settles it.
    if any_call(expression, &|call| {
        (is(call, "polars.lit") && matches!(call.argument("value"), Some(Value::Boolean(None))))
            || entry_of(call).applies() == dageist_catalog::Applies::Condition
    }) {
        return false;
    }
    let Ok(subexpression) = checked_expression(
        expression.root().clone(),
        expression.methods()[..upto.min(expression.methods().len())].to_vec(),
    ) else {
        return false;
    };
    let (Some(select), Ok(id)) = (dageist_catalog::entry("LazyFrame.select"), StepId::new("s"))
    else {
        return false;
    };
    let Ok(call) = checked_call(
        select,
        vec![(
            "named_exprs",
            Value::Pairs(vec![(
                Value::Columns(vec!["out".to_owned()]),
                Value::Expression(subexpression),
            )]),
        )],
    ) else {
        return false;
    };
    let Ok(step) = Step::new(id.clone(), call) else {
        return false;
    };
    let Ok(document) = Document::new(vec![step]) else {
        return false;
    };
    asked::first_rows(&document, frames).is_some_and(|rows| {
        rows.height() > 0
            && rows
                .columns()
                .first()
                .is_some_and(|column| column.null_count() == rows.height())
    })
}

/// Whether a call undoes the argument `parameter` of the call `call`.
type Undo<'a> = &'a dyn Fn(&Call, &str) -> bool;

/// `value` with every argument `undo` names undone, in the calls it holds.
fn value_without(value: &Value, undo: Undo<'_>) -> Value {
    match value {
        Value::Expression(expression) => Value::Expression(
            expression_without(expression, undo).unwrap_or_else(|| expression.clone()),
        ),
        Value::List(items) => {
            Value::List(items.iter().map(|item| value_without(item, undo)).collect())
        }
        Value::Pairs(pairs) => Value::Pairs(
            pairs
                .iter()
                .map(|(key, entry)| (value_without(key, undo), value_without(entry, undo)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `call` with the arguments `undo` names, and those in the calls it holds, undone.
fn call_without(call: &Call, undo: Undo<'_>) -> Option<Call> {
    let given: Vec<(&str, Value)> = call
        .arguments()
        .iter()
        .filter(|given| !undo(call, given.parameter()))
        .map(|given| (given.parameter(), value_without(given.value(), undo)))
        .collect();
    checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
}

/// `expression` with the arguments `undo` names undone.
fn expression_without(expression: &Expression, undo: Undo<'_>) -> Option<Expression> {
    let root = match expression.root() {
        Root::Call(call) => Root::Call(call_without(call, undo)?),
        other => other.clone(),
    };
    let methods = expression
        .methods()
        .iter()
        .map(|method| call_without(method, undo))
        .collect::<Option<Vec<_>>>()?;
    checked_expression(root, methods).ok()
}

/// The step with `change` made of its call and of each call after it in a group by, which gives
/// `None` where it changes none of them or the step cannot be made.
fn step_made(step: &Step, change: &dyn Fn(&Call) -> Option<Call>) -> Option<Step> {
    let changes: Vec<Option<Call>> = std::iter::once(step.call())
        .chain(step.methods())
        .map(change)
        .collect();
    if changes.iter().all(Option::is_none) {
        return None;
    }
    let mut calls = std::iter::once(step.call())
        .chain(step.methods())
        .zip(changes)
        .map(|(call, changed)| changed.unwrap_or_else(|| call.clone()));
    let first = calls.next()?;
    Step::with_methods(step.id().clone(), first, calls.collect()).ok()
}

/// The case with the arguments `undo` names undone, the same in all else.
fn case_without(case: &Case, undo: Undo<'_>) -> Option<Case> {
    let step = &case.document.steps()[0];
    let rebuilt = step_made(step, &|call| call_without(call, undo))?;
    Some(Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document: Document::new(vec![rebuilt]).ok()?,
    })
}

/// The case with no window that explodes: each is the window the same call makes when it is not
/// told how to map.
fn case_without_explodes(case: &Case) -> Option<Case> {
    case_without(case, &|call, parameter| {
        has_explode(call) && parameter == "mapping_strategy"
    })
}

/// A null literal, which every dtype holds, as an expression.
fn a_null_literal() -> Option<Expression> {
    let literal = checked_call(
        dageist_catalog::entry("polars.lit")?,
        vec![("value", Value::Boolean(None))],
    )
    .ok()?;
    checked_expression(Root::Call(literal), Vec::new()).ok()
}

/// Whether `parameter` of the call is a value that Polars casts to the dtype of what the call
/// follows, as the values a replacement lists are.
fn is_a_replaced_value(call: &Call, parameter: &str) -> bool {
    matches!(call.entry_id(), "Expr.replace" | "Expr.replace_strict")
        && matches!(parameter, "old" | "new")
}

/// The case with no bound given to any `clip`, which is then the expression it follows, and the
/// values of every replacement made null, which every dtype holds, for a replacement is no
/// expression without them.
fn case_without_bounds(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        let replaced = is_a_replaced_value(call, "old");
        let clipped = is(call, "Expr.clip");
        if !replaced && !clipped {
            return None;
        }
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .filter(|given| {
                !(clipped && matches!(given.parameter(), "lower_bound" | "upper_bound"))
            })
            .map(|given| {
                if replaced && is_a_replaced_value(call, given.parameter()) {
                    let null = a_null_literal().expect("a null literal");
                    (given.parameter(), Value::Expression(null))
                } else {
                    (given.parameter(), given.value().clone())
                }
            })
            .collect();
        checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
    })
}

/// `call` and the calls it holds, each made into what `change` gives it, which is the call itself
/// where it is `None`.
fn call_changed(call: &Call, change: &dyn Fn(&Call) -> Option<Call>) -> Option<Call> {
    let given: Vec<(&str, Value)> = call
        .arguments()
        .iter()
        .map(|given| (given.parameter(), value_changed(given.value(), change)))
        .collect();
    let rebuilt = checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()?;
    Some(change(&rebuilt).unwrap_or(rebuilt))
}

fn value_changed(value: &Value, change: &dyn Fn(&Call) -> Option<Call>) -> Value {
    match value {
        Value::Expression(expression) => Value::Expression(
            expression_changed(expression, change).unwrap_or_else(|| expression.clone()),
        ),
        Value::List(items) => Value::List(
            items
                .iter()
                .map(|item| value_changed(item, change))
                .collect(),
        ),
        Value::Pairs(pairs) => Value::Pairs(
            pairs
                .iter()
                .map(|(key, entry)| (value_changed(key, change), value_changed(entry, change)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn expression_changed(
    expression: &Expression,
    change: &dyn Fn(&Call) -> Option<Call>,
) -> Option<Expression> {
    let root = match expression.root() {
        Root::Call(call) => Root::Call(call_changed(call, change)?),
        other => other.clone(),
    };
    let methods = expression
        .methods()
        .iter()
        .map(|method| call_changed(method, change))
        .collect::<Option<Vec<_>>>()?;
    checked_expression(root, methods).ok()
}

/// The case with every call that `change` gives another call made into it, the same in all else.
pub fn case_changed(case: &Case, change: &dyn Fn(&Call) -> Option<Call>) -> Option<Case> {
    let step = &case.document.steps()[0];
    let rebuilt = step_made(step, &|call| call_changed(call, change))?;
    Some(Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document: Document::new(vec![rebuilt]).ok()?,
    })
}

/// Whether the call is a difference, which casts unsigned integers to the signed dtype of its
/// result, strictly.
fn is_a_difference(call: &Call) -> bool {
    is(call, "Expr.diff")
}

/// Whether the reason is the failed cast of an unsigned integer to a signed dtype. A difference
/// makes such a cast where a subtraction wrapped to a value beyond the dtype.
fn is_an_unsigned_cast_to_a_signed_one(reason: &str) -> bool {
    reason.starts_with("conversion from `u") && reason.contains("` to `i")
}

/// Whether the call casts strictly, so that it refuses a value its dtype cannot hold. Such a call
/// is a `cast`, with two exceptions. One is told to wrap values that overflow. The other is told to
/// give a null where a value does not cast. A test of closeness and a fill by a value or of NaN are
/// also such calls. They cast their operands to the supertype, as a strict cast does. So is a
/// strict replacement asked for a dtype and given no default.
fn is_a_strict_cast(call: &Call) -> bool {
    is_a_count_of_characters(call)
        || is(call, "Expr.is_close")
        || (is(call, "Expr.fill_null") && call.argument("value").is_some())
        || is(call, "Expr.fill_nan")
        // Given no default it casts what replaces to the dtype strictly, and given one it
        // casts as a cast that gives a null does, which refuses no value.
        || (is(call, "Expr.replace_strict")
            && call.argument("return_dtype").is_some()
            && call.argument("default").is_none())
        || (is(call, "Expr.cast")
            && !matches!(
                call.argument("wrap_numerical"),
                Some(Value::Boolean(Some(true)))
            )
            && !matches!(call.argument("strict"), Some(Value::Boolean(Some(false)))))
}

/// The `str` methods that take a count of characters, and the parameters that hold it: Polars casts
/// a count to an integer strictly, to a signed one for the offset and how many to keep from the
/// beginning or the end, and to an unsigned one for how long, so that a negative length, the
/// infinity or the NaN of a float, or a value out of the range is refused at execution.
const COUNTS_OF_CHARACTERS: [(&str, &[&str]); 6] = [
    ("Expr.str.head", &["n"]),
    ("Expr.str.pad_end", &["length"]),
    ("Expr.str.pad_start", &["length"]),
    ("Expr.str.slice", &["offset", "length"]),
    ("Expr.str.tail", &["n"]),
    ("Expr.str.zfill", &["length"]),
];

/// The parameters of the call that hold a count of characters, which are given, if it is a `str`
/// method that takes one.
fn counts_of(call: &Call) -> Vec<&'static str> {
    COUNTS_OF_CHARACTERS
        .iter()
        .filter(|(id, _)| is(call, id))
        .flat_map(|(_, names)| names.iter().copied())
        .filter(|name| call.argument(name).is_some())
        .collect()
}

/// Whether the call is a `str` method that is given a count of characters.
fn is_a_count_of_characters(call: &Call) -> bool {
    !counts_of(call).is_empty()
}

/// The integer `number` as a literal.
fn an_integer(number: i64) -> Option<Expression> {
    let literal = checked_call(
        dageist_catalog::entry("polars.lit")?,
        vec![("value", Value::Integer(number))],
    )
    .ok()?;
    checked_expression(Root::Call(literal), Vec::new()).ok()
}

/// The integer 1 as a literal, which every count casts without a failure.
fn the_integer_one() -> Option<Expression> {
    an_integer(1)
}

/// The call with the count of every parameter that holds one made the integer 1, which casts
/// without a failure.
fn without_counts(call: &Call) -> Option<Call> {
    let counts = counts_of(call);
    let one = the_integer_one()?;
    let given: Vec<(&str, Value)> = call
        .arguments()
        .iter()
        .map(|given| {
            let value = if counts.contains(&given.parameter()) {
                Value::Expression(one.clone())
            } else {
                given.value().clone()
            };
            (given.parameter(), value)
        })
        .collect();
    checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
}

/// The case with no strict cast: each gives a null where a value does not cast, a test of closeness
/// is the comparison of what it compares and a fill by a value a fill forward, which cast nothing,
/// a count of characters is the integer 1, which casts without a failure, and a replacement is not
/// asked for a dtype, which casts nothing. Where `differences`, each difference is a fill forward
/// too, which casts nothing.
fn case_without_strict_casts(case: &Case, differences: bool) -> Option<Case> {
    case_changed(case, &|call| {
        if differences && is_a_difference(call) {
            return checked_call(dageist_catalog::entry("Expr.forward_fill")?, Vec::new()).ok();
        }
        if !is_a_strict_cast(call) {
            return None;
        }
        if is_a_count_of_characters(call) {
            return without_counts(call);
        }
        if is(call, "Expr.is_close") {
            let other = call.argument("other")?.clone();
            return checked_call(dageist_catalog::entry("Expr.gt")?, vec![("other", other)]).ok();
        }
        if is(call, "Expr.fill_null") || is(call, "Expr.fill_nan") {
            return checked_call(dageist_catalog::entry("Expr.forward_fill")?, Vec::new()).ok();
        }
        let strict = is(call, "Expr.cast");
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .filter(|given| given.parameter() != if strict { "strict" } else { "return_dtype" })
            .map(|given| (given.parameter(), given.value().clone()))
            .chain(strict.then_some(("strict", Value::Boolean(Some(false)))))
            .collect();
        checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
    })
}

/// Whether Polars refuses the case for a failed cast still when no cast is strict: the cast
/// is then no cause of it. Which of two failures of a query plan Polars names depends on which
/// thread gets there first, so the case is run again.
fn refused_for_a_failed_cast_without_strict_casts(case: &Case, differences: bool) -> Option<bool> {
    changed(case_without_strict_casts(case, differences), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                has_no_location(&refusal) && is_a_failed_cast(&refusal.reason)
            })
        })
    })
}

/// The control, if it is a case other than the one asked about: where nothing in the case is
/// what the control undoes, it is the case itself, which shows nothing of its cause.
pub fn changed(control: Option<Case>, case: &Case) -> Option<Case> {
    control.filter(|control| control.document.write() != case.document.write())
}

/// Whether the reason is one that only a strict replacement given no default is refused for.
fn is_a_strict_replacement_refusal(reason: &str) -> bool {
    reason.contains("incomplete mapping")
        || reason.contains("cannot use values of type")
        || reason.contains("must specify which values to replace")
}

/// The case with each strict replacement given no default made one that is given a null default,
/// which leaves no value unmapped.
fn case_with_defaults(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is(call, "Expr.replace_strict") || call.argument("default").is_some() {
            return None;
        }
        let mut given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| (given.parameter(), given.value().clone()))
            .collect();
        given.push(("default", Value::Expression(a_null_literal()?)));
        checked_call(dageist_catalog::entry("Expr.replace_strict")?, given).ok()
    })
}

/// Whether Polars refuses the case for an incomplete mapping, or for values that cannot replace
/// the column's, still when each strict replacement has a default: the default is then no cause.
/// `None` where no replacement lacks one.
fn refused_for_an_incomplete_mapping_with_defaults(case: &Case, reason: &str) -> Option<bool> {
    changed(case_with_defaults(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                is_a_strict_replacement_refusal(&refusal.reason) || refusal.reason == reason
            })
        })
    })
}

/// Whether the call replaces every match: `str.replace_all`, and `str.replace` given a negative
/// count, which Polars takes to be all of them.
fn replaces_every_match(call: &Call) -> bool {
    is(call, "Expr.str.replace_all")
        || (is(call, "Expr.str.replace")
            && matches!(call.argument("n"), Some(Value::Integer(count)) if *count < 0))
}

/// What Polars says of a replacement of every match whose null value it takes as a scalar.
const A_NULL_VALUE_OF_A_REPLACEMENT: &str = "value cannot be 'null' in 'replace' expression";

/// Whether the reason is that a `Datetime` could not be cast to one counted in nanoseconds.
fn is_a_failed_cast_to_nanoseconds(reason: &str) -> bool {
    is_a_failed_cast(reason) && reason.contains("` to `datetime[ns")
}

/// Whether the call changes the time unit of a `Datetime` to nanoseconds.
fn is_a_cast_to_nanoseconds(call: &Call) -> bool {
    is(call, "Expr.dt.cast_time_unit")
        && matches!(call.argument("time_unit"), Some(Value::Choice(word)) if word == "ns")
}

/// The case with each cast to nanoseconds made a cast to milliseconds.
fn case_with_milliseconds(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is_a_cast_to_nanoseconds(call) {
            return None;
        }
        checked_call(
            entry_of(call),
            vec![("time_unit", Value::Choice("ms".to_owned()))],
        )
        .ok()
    })
}

/// Whether Polars refuses the case for a cast to nanoseconds still when each cast is to
/// milliseconds: the unit is then no cause. `None` where no cast is to nanoseconds.
fn refused_for_nanoseconds_with_milliseconds(case: &Case) -> Option<bool> {
    changed(case_with_milliseconds(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| is_a_failed_cast_to_nanoseconds(&refusal.reason))
        })
    })
}

/// The components `dt.replace` and the functions that make a `Date`, a `Datetime` or a `Time` are
/// given, which they cast to the integers of the calendar.
const DATETIME_COMPONENTS: [&str; 7] = [
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "second",
    "microsecond",
];

/// The subexpressions `duration` is given, which it casts to integers as the calendar's are.
const DURATION_COMPONENTS: [&str; 8] = [
    "weeks",
    "days",
    "hours",
    "minutes",
    "seconds",
    "milliseconds",
    "microseconds",
    "nanoseconds",
];

/// The subexpressions that the call is given to cast: a `Duration`'s, or a date's.
fn components_of(call: &Call) -> &'static [&'static str] {
    if is(call, "polars.duration") {
        &DURATION_COMPONENTS
    } else {
        &DATETIME_COMPONENTS
    }
}

/// Whether the parameter of the call holds a subexpression that it casts.
fn is_a_component_of(call: &Call, parameter: &str) -> bool {
    components_of(call).contains(&parameter)
}

/// Whether the reason is that the components of a date or of a time are invalid. A day of 0 and a
/// negative minute are examples.
fn is_a_refusal_of_the_components_of_a_date(reason: &str) -> bool {
    reason.contains("Invalid date components") || reason.contains("Invalid time components")
}

/// Whether the reason is one that Polars refuses a component of a date with: invalid components, or
/// a value that does not cast to the integer of the subexpression, as the NaN of an arc is not.
fn is_a_refusal_of_a_date_component(reason: &str) -> bool {
    is_a_refusal_of_the_components_of_a_date(reason) || is_a_failed_cast(reason)
}

/// Whether the call is given a component of a date or a time to cast: a `dt.replace`, or one of the
/// functions that make a `Date`, a `Datetime`, a `Time` or a `Duration` of subexpressions, which
/// cast each as it does.
fn is_given_a_date_component(call: &Call) -> bool {
    (is(call, "Expr.dt.replace")
        || is(call, "polars.date")
        || is(call, "polars.datetime")
        || is(call, "polars.time")
        || is(call, "polars.duration"))
        && components_of(call)
            .iter()
            .any(|subexpression| call.argument(subexpression).is_some())
}

/// The case with each subexpression that a call is given made the integer `1`.
fn case_with_ones_as_the_components(case: &Case) -> Option<Case> {
    let one = checked_expression(
        Root::Call(
            checked_call(
                dageist_catalog::entry("polars.lit")?,
                vec![("value", Value::Integer(1))],
            )
            .ok()?,
        ),
        Vec::new(),
    )
    .ok()?;
    case_changed(case, &|call| {
        if !is_given_a_date_component(call) {
            return None;
        }
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                let value = if is_a_component_of(call, given.parameter()) {
                    Value::Expression(one.clone())
                } else {
                    given.value().clone()
                };
                (given.parameter(), value)
            })
            .collect();
        checked_call(entry_of(call), given).ok()
    })
}

/// Whether Polars refuses the case for what `reason` says still when each subexpression is the
/// integer `1`. The values of the subexpression are then no cause. `reason` is the case's own
/// objection. The ones make a date, whose cast Polars may refuse. That refusal does not show that a
/// refusal for the components is for a subexpression. `None` where no call is given a
/// subexpression.
fn refused_for_a_date_component_with_ones(case: &Case, reason: fn(&str) -> bool) -> Option<bool> {
    changed(case_with_ones_as_the_components(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| reason(&refusal.reason))
        })
    })
}

/// Whether the reason is that a string could not be cast to the integer of a subexpression, as the
/// string of a column of durations is not.
fn is_a_failed_cast_of_a_string(reason: &str) -> bool {
    is_a_failed_cast(reason) && reason.starts_with("conversion from `str` to `")
}

/// Whether the expression is a string literal, as `"1"` is, and nothing more.
fn is_a_string_literal(expression: &Expression) -> bool {
    expression.methods().is_empty()
        && matches!(expression.root(), Root::Call(root)
            if is(root, "polars.lit")
                && (matches!(root.argument("value"), Some(Value::String(_)))
                    || matches!(root.argument("dtype"), Some(Value::Dtype(dtype)) if dtype.to_string() == "String")))
}

/// Whether the call is given subexpressions that are each a literal, one of them a string literal,
/// as `"1"` is. Polars parses it at schema resolution, whether or not it evaluates the
/// subexpression. The tables measured a string column that is not numeric, and refuse it. A
/// subexpression that is a column or an expression is not one: Polars casts it when it evaluates
/// the subexpression, which it may not.
fn is_given_only_literals_one_a_string(call: &Call) -> bool {
    let literal = |expression: &Expression| {
        is_a_string_literal(expression)
            || (expression.methods().is_empty()
                && matches!(expression.root(), Root::Call(root) if is(root, "polars.lit")))
    };
    let mut string_given = false;
    is_given_a_date_component(call)
        && DATETIME_COMPONENTS
            .iter()
            .all(|subexpression| match call.argument(subexpression) {
                Some(Value::Expression(expression)) => {
                    string_given |= is_a_string_literal(expression);
                    literal(expression)
                }
                Some(_) => false,
                None => true,
            })
        && string_given
}

/// The case with each subexpression that a call is given that is a string literal made the literal
/// `value`, and the other subexpressions as they are.
fn case_with_the_string_components_as(case: &Case, value: Value) -> Option<Case> {
    let literal = checked_expression(
        Root::Call(
            checked_call(
                dageist_catalog::entry("polars.lit")?,
                vec![("value", value)],
            )
            .ok()?,
        ),
        Vec::new(),
    )
    .ok()?;
    case_changed(case, &|call| {
        if !is_given_a_date_component(call) {
            return None;
        }
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                let value = match given.value() {
                    Value::Expression(subexpression)
                        if is_a_component_of(call, given.parameter())
                            && is_a_string_literal(subexpression) =>
                    {
                        Value::Expression(literal.clone())
                    }
                    other => other.clone(),
                };
                (given.parameter(), value)
            })
            .collect();
        checked_call(entry_of(call), given).ok()
    })
}

/// Whether Polars refuses the case for what `reason` says with each string literal that a
/// subexpression is made the string `x`. No subexpression parses `x` into a numeric value. Polars
/// then evaluates the subexpression, and what it refuses is a cause. `None` where no call is given
/// a subexpression.
fn refused_for_a_string_component_as_x(case: &Case, reason: fn(&str) -> bool) -> Option<bool> {
    changed(
        case_with_the_string_components_as(case, Value::String("x".to_owned())),
        case,
    )
    .map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| reason(&refusal.reason))
        })
    })
}

/// The case with each subexpression that a call is given made the literal `value`.
fn case_with_the_components_as(case: &Case, value: Value) -> Option<Case> {
    let literal = checked_expression(
        Root::Call(
            checked_call(
                dageist_catalog::entry("polars.lit")?,
                vec![("value", value)],
            )
            .ok()?,
        ),
        Vec::new(),
    )
    .ok()?;
    case_changed(case, &|call| {
        if !is_given_a_date_component(call) {
            return None;
        }
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                let value = if is_a_component_of(call, given.parameter()) {
                    Value::Expression(literal.clone())
                } else {
                    given.value().clone()
                };
                (given.parameter(), value)
            })
            .collect();
        checked_call(entry_of(call), given).ok()
    })
}

/// Whether Polars refuses the case for what `reason` says with each subexpression the literal
/// `value`: it then evaluates the subexpression, and what it refuses is a cause. Polars that never
/// evaluates a subexpression allows the case. `None` where no call is given a subexpression.
fn refused_for_a_component_with(
    case: &Case,
    value: Value,
    reason: fn(&str) -> bool,
) -> Option<bool> {
    changed(case_with_the_components_as(case, value), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| reason(&refusal.reason))
        })
    })
}

/// Whether the tables stop refusing the case for what `reason` says once each subexpression is the
/// integer `1`. They then judge it as the integer column they measured. The case may be refused for
/// another reason still, as a pivot's aggregate is by its rule.
fn the_tables_stop_refusing_the_components_as_ones(case: &Case, reason: fn(&str) -> bool) -> bool {
    changed(case_with_the_components_as(case, Value::Integer(1)), case).is_some_and(|control| {
        !matches!(
            predict(&control).verdict,
            Verdict::Refuses(refused) if reason(&refused.reason)
        )
    })
}

/// Whether the reason is one that Polars refuses a format with: that it cannot format the dtype
/// with it, that a duration has no such format, or that it is not a format of a method that writes
/// a string.
fn is_a_format_refusal(reason: &str) -> bool {
    reason.contains("cannot format ")
        || reason.contains("not supported for Duration type")
        || reason.contains("is not a valid `to_string` format")
}

/// Whether the call formats a `Datetime` as a string, given a format literal.
fn is_a_writing_with_a_format(call: &Call) -> bool {
    (is(call, "Expr.dt.strftime") || is(call, "Expr.dt.to_string"))
        && matches!(call.argument("format"), Some(Value::String(_)))
}

/// The case with the format of each writing made `iso`.
fn case_with_iso_formats(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is_a_writing_with_a_format(call) {
            return None;
        }
        checked_call(
            dageist_catalog::entry(call.entry_id())?,
            vec![("format", Value::String("iso".to_owned()))],
        )
        .ok()
    })
}

/// Whether Polars refuses the case for a format still when each is `iso`: the format is then no
/// cause. `None` where no writing is given a format.
fn refused_for_a_format_with_iso(case: &Case) -> Option<bool> {
    changed(case_with_iso_formats(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| is_a_format_refusal(&refusal.reason))
        })
    })
}

/// What Polars says of a join whose key is not elementwise.
fn is_a_key_that_is_not_elementwise(reason: &str) -> bool {
    reason.contains("all join key expressions must be elementwise")
}

/// Whether the call parses a string as a `Date`, a `Datetime` or a `Time` and is given no format.
fn is_a_parse_given_no_format(call: &Call) -> bool {
    matches!(
        call.entry_id(),
        "Expr.str.to_date" | "Expr.str.to_datetime" | "Expr.str.to_time" | "Expr.str.strptime"
    ) && call.argument("format").is_none()
}

/// The case with each string parse that is given no format given one.
fn case_with_formats_given(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is_a_parse_given_no_format(call) {
            return None;
        }
        let mut given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| (given.parameter(), given.value().clone()))
            .collect();
        given.push(("format", Value::String("%Y-%m-%d".to_owned())));
        checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
    })
}

/// Whether Polars refuses the case for a key that is not elementwise still when each string parse
/// is given a format: the format it infers is then no cause. `None` where no parse is given none.
fn refused_for_an_inferred_format(case: &Case) -> Option<bool> {
    changed(case_with_formats_given(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| is_a_key_that_is_not_elementwise(&refusal.reason))
        })
    })
}

/// What Polars says of a replacement whose value has other numbers of values than the string it
/// follows.
const A_VALUE_OF_ANOTHER_LENGTH: &str = "does not match string column length";

/// Whether `expression` replaces what a pattern matches in an expression whose root is a literal,
/// in it or in an expression it holds.
fn holds_a_replacement_of_a_literal(expression: &Expression) -> bool {
    let replaces =
        |method: &Call| is(method, "Expr.str.replace") || is(method, "Expr.str.replace_all");
    let root_is_a_string = root_is_a_string_of_literals(expression);
    (root_is_a_string && expression.methods().iter().any(replaces))
        || std::iter::once(expression.root())
            .filter_map(|root| match root {
                Root::Call(call) => Some(call),
                Root::Input(_) | Root::Hole => None,
            })
            .chain(expression.methods())
            .any(|call| {
                operands(call)
                    .into_iter()
                    .any(|(_, inside)| holds_a_replacement_of_a_literal(inside))
            })
}

/// `call` with the root of each expression that is a literal and holds a replacement made the
/// column `g`, which holds a string in every row.
fn call_with_string_columns(call: &Call) -> Option<Call> {
    call_with_columns_for(call, &holds_a_replacement_of_a_literal_alone, "g")
}

/// `call` with the root of each expression that `is_it` accepts made the column `column`.
fn call_with_columns_for(
    call: &Call,
    is_it: &dyn Fn(&Expression) -> bool,
    column: &str,
) -> Option<Call> {
    call_with_columns_cut_for(
        call,
        is_it,
        &|_| column.to_owned(),
        &|_| None,
        &|_| false,
        &string_made_of_literals,
        false,
    )
}

/// As [`call_with_columns_for`], with the column each expression is made `column_of` says of it,
/// cast to the dtype `cast_to` says of it, if it does, and each expression made so is truncated
/// after its first method that `cut_after` accepts: what follows is no subexpression of what the
/// column stands in for. The first methods of each expression made so, as many as `skipped` says of
/// it, are left out, for the column stands in for what they made.
fn call_with_columns_cut_for(
    call: &Call,
    is_it: &dyn Fn(&Expression) -> bool,
    column_of: &dyn Fn(&Expression) -> String,
    cast_to: &dyn Fn(&Expression) -> Option<Value>,
    cut_after: &dyn Fn(&Call) -> bool,
    skipped: &dyn Fn(&Expression) -> usize,
    literal_string: bool,
) -> Option<Call> {
    struct Replacing<'a> {
        is_it: &'a dyn Fn(&Expression) -> bool,
        column_of: &'a dyn Fn(&Expression) -> String,
        cast_to: &'a dyn Fn(&Expression) -> Option<Value>,
        cut_after: &'a dyn Fn(&Call) -> bool,
        skipped: &'a dyn Fn(&Expression) -> usize,
        literal_string: bool,
    }
    fn value(held: &Value, replacing: &Replacing) -> Option<Value> {
        Some(match held {
            Value::Expression(expression) => {
                Value::Expression(expression_of_columns(expression, replacing)?)
            }
            Value::List(items) => Value::List(
                items
                    .iter()
                    .map(|item| value(item, replacing))
                    .collect::<Option<Vec<_>>>()?,
            ),
            Value::Pairs(pairs) => Value::Pairs(
                pairs
                    .iter()
                    .map(|(key, entry)| Some((value(key, replacing)?, value(entry, replacing)?)))
                    .collect::<Option<Vec<_>>>()?,
            ),
            other => other.clone(),
        })
    }
    fn expression_of_columns(expression: &Expression, replacing: &Replacing) -> Option<Expression> {
        let replaced = (replacing.is_it)(expression);
        let root = if replaced && replacing.literal_string {
            Root::Call(
                checked_call(
                    dageist_catalog::entry("polars.lit")?,
                    vec![("value", Value::String((replacing.column_of)(expression)))],
                )
                .ok()?,
            )
        } else if replaced {
            Root::Call(
                checked_call(
                    dageist_catalog::entry("polars.col")?,
                    vec![(
                        "name",
                        Value::Columns(vec![(replacing.column_of)(expression)]),
                    )],
                )
                .ok()?,
            )
        } else {
            match expression.root() {
                Root::Call(root) => Root::Call(call_replaced(root, replacing)?),
                other => other.clone(),
            }
        };
        let mut methods = Vec::new();
        if replaced && let Some(dtype) = (replacing.cast_to)(expression) {
            methods.push(
                checked_call(dageist_catalog::entry("Expr.cast")?, vec![("dtype", dtype)]).ok()?,
            );
        }
        // What the column stands in for is what the first methods made of the root, which are
        // left out.
        let left_out = if replaced {
            (replacing.skipped)(expression)
        } else {
            0
        };
        for method in expression.methods().iter().skip(left_out) {
            methods.push(call_replaced(method, replacing)?);
            if replaced && (replacing.cut_after)(method) {
                break;
            }
        }
        checked_expression(root, methods).ok()
    }
    fn call_replaced(call: &Call, replacing: &Replacing) -> Option<Call> {
        let given = call
            .arguments()
            .iter()
            .map(|given| Some((given.parameter(), value(given.value(), replacing)?)))
            .collect::<Option<Vec<_>>>()?;
        checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
    }
    call_replaced(
        call,
        &Replacing {
            is_it,
            column_of,
            cast_to,
            cut_after,
            skipped,
            literal_string,
        },
    )
}

/// How many methods make the string of a struct of literals. They are the ones up to its
/// `json_encode`, which give a scalar and write it as a string. For this reason, a string column
/// stands in for the expression from there. Zero for any other expression.
fn string_made_of_literals(expression: &Expression) -> usize {
    match expression.root() {
        Root::Call(root) if is(root, "polars.struct") => expression
            .methods()
            .iter()
            .position(|method| is(method, "Expr.struct.json_encode"))
            .filter(|at| gives_a_scalar_of_literals(expression, *at))
            .map_or(0, |at| at + 1),
        _ => 0,
    }
}

/// Whether the root of the expression is a string literal, or a struct of literals that it writes
/// as a string.
fn root_is_a_string_of_literals(expression: &Expression) -> bool {
    matches!(expression.root(), Root::Call(root) if is(root, "polars.lit"))
        || string_made_of_literals(expression) > 0
}

/// Whether the root of the expression itself, and not of one it holds, is a literal, and the
/// expression replaces.
fn holds_a_replacement_of_a_literal_alone(expression: &Expression) -> bool {
    root_is_a_string_of_literals(expression)
        && expression
            .methods()
            .iter()
            .any(|method| is(method, "Expr.str.replace") || is(method, "Expr.str.replace_all"))
}

/// Whether Polars refuses the case for a value of another length still when the literal of each
/// replacement is a string column: the literal is then no cause. `None` where no expression whose
/// root is a literal holds a replacement.
fn refused_for_a_value_of_another_length_with_columns(case: &Case) -> Option<bool> {
    let step = &case.document.steps()[0];
    let rebuilt = step_made(step, &call_with_string_columns)?;
    let control = Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document: Document::new(vec![rebuilt]).ok()?,
    };
    changed(Some(control), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| refusal.reason.contains(A_VALUE_OF_ANOTHER_LENGTH))
        })
    })
}

/// What Polars says of a replacement of a pattern, or of many values, that is given a count above
/// one.
const A_COUNT_OF_A_REPLACEMENT: &str = "with 'n > 1' not yet supported";

/// The case with each replacement given no count, which is the first match.
fn case_without_counts(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is(call, "Expr.str.replace") || call.argument("n").is_none() {
            return None;
        }
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .filter(|given| given.parameter() != "n")
            .map(|given| (given.parameter(), given.value().clone()))
            .collect();
        checked_call(dageist_catalog::entry("Expr.str.replace")?, given).ok()
    })
}

/// Whether Polars refuses the case for a count above one still when each replacement is given
/// none: the count is then no cause. `None` where no replacement has one to leave out.
fn refused_for_a_count_without_counts(case: &Case) -> Option<bool> {
    changed(case_without_counts(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| refusal.reason.contains(A_COUNT_OF_A_REPLACEMENT))
        })
    })
}

/// A string literal, which is no null.
fn a_string_literal() -> Option<Expression> {
    let literal = checked_call(
        dageist_catalog::entry("polars.lit")?,
        vec![("value", Value::String("x".to_owned()))],
    )
    .ok()?;
    checked_expression(Root::Call(literal), Vec::new()).ok()
}

/// The case with the value of each replacement of every match made a string literal.
fn case_with_string_values(case: &Case) -> Option<Case> {
    case_with_string_values_of(case, &replaces_every_match)
}

/// Whether the call replaces what a pattern matches, the first match or each.
fn is_a_string_replacement(call: &Call) -> bool {
    is(call, "Expr.str.replace") || is(call, "Expr.str.replace_all")
}

/// Whether Polars refuses the case for the length of a value still when the value of each
/// replacement is a string literal: the many values are then no cause. `None` where no replacement
/// has one to change.
fn refused_for_another_length_with_string_values(case: &Case) -> Option<bool> {
    changed(
        case_with_string_values_of(case, &is_a_string_replacement),
        case,
    )
    .map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| refusal.reason.contains(A_VALUE_OF_ANOTHER_LENGTH))
        })
    })
}

/// Whether Polars refuses the case for the length of a value still when no call is a window: the
/// window is then no cause. `None` where no call is one.
fn refused_for_another_length_without_windows(case: &Case) -> Option<bool> {
    changed(case_without_windows(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| refusal.reason.contains(A_VALUE_OF_ANOTHER_LENGTH))
        })
    })
}

/// The case with the value of each call `which` accepts made a string literal.
fn case_with_string_values_of(case: &Case, which: &dyn Fn(&Call) -> bool) -> Option<Case> {
    case_changed(case, &|call| {
        if !which(call) {
            return None;
        }
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                let value = if given.parameter() == "value" {
                    Value::Expression(a_string_literal()?)
                } else {
                    given.value().clone()
                };
                Some((given.parameter(), value))
            })
            .collect::<Option<_>>()?;
        checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
    })
}

/// Whether Polars refuses the case for a null value still when the value of each replacement of
/// every match is a string: the value is then no cause. `None` where no replacement of every match
/// has one to change.
fn refused_for_a_null_value_with_string_values(case: &Case) -> Option<bool> {
    changed(case_with_string_values(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| refusal.reason.contains(A_NULL_VALUE_OF_A_REPLACEMENT))
        })
    })
}

/// Whether the call drops the nulls or the NaNs of what it follows.
fn is_a_drop(call: &Call) -> bool {
    is(call, "Expr.drop_nulls") || is(call, "Expr.drop_nans")
}

/// The case with each drop made a fill of nulls forward, which gives as many values as it is
/// given, of the dtype it is given.
fn case_without_drops(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        is_a_drop(call)
            .then(|| checked_call(dageist_catalog::entry("Expr.forward_fill")?, Vec::new()).ok())
            .flatten()
    })
}

/// Whether Polars refuses the case for lengths still when no call drops: the drop is then no cause
/// of the refusal, which the rows' lengths are.
fn refused_for_lengths_without_drops(case: &Case) -> Option<bool> {
    changed(case_without_drops(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| has_no_location(&refusal) && is_lengths(&refusal.reason))
        })
    })
}

/// What a replacement is refused with when what replaces it has fewer values than what it replaces.
const NEW_AS_LONG_AS_OLD: &str = "must have the same length as `old`";

/// What a replacement is refused with when its default has neither as many values as its input nor
/// one.
const DEFAULT_AS_LONG_AS_INPUT: &str = "must have the same length as the input or have length 1";

/// Whether the reason is one of the two a replacement is refused with for a number of values.
fn is_a_replacement_count(reason: &str) -> bool {
    reason.contains(NEW_AS_LONG_AS_OLD) || reason.contains(DEFAULT_AS_LONG_AS_INPUT)
}

/// Whether Polars refuses the case for the reason given still when no call drops. A replacement has
/// two such refusals. The first requires as many new values as values to replace. The second
/// requires a default of the input's length or of length 1. For these, the words must be the same.
/// Another refusal about lengths does not count, as a fill in place of the drop may get one for its
/// own reasons.
fn refused_for_lengths_without_drops_as(case: &Case, reason: &str) -> Option<bool> {
    changed(case_without_drops(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                has_no_location(&refusal)
                    && if reason.contains(NEW_AS_LONG_AS_OLD) {
                        refusal.reason.contains(NEW_AS_LONG_AS_OLD)
                    } else if reason.contains(DEFAULT_AS_LONG_AS_INPUT) {
                        refusal.reason.contains(DEFAULT_AS_LONG_AS_INPUT)
                    } else {
                        is_lengths(&refusal.reason)
                    }
            })
        })
    })
}

/// Whether Polars refuses the case for the reason the tables gave once each drop is a fill of nulls
/// forward: the rows are then given, and show the schema that they contradict, so the drop was why
/// they did not. Polars allows the case as it is.
fn refused_with_each_drop_a_fill(case: &Case, reason: &str) -> bool {
    changed(case_without_drops(case), case).is_some_and(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| refusal.reason == reason)
        })
    })
}

/// Whether Polars refuses the case for the test for NaN still when no call drops: the drop is
/// then no cause of it, and the dtype the test is not supported for is.
fn refused_for_a_test_of_nan_without_drops(case: &Case) -> Option<bool> {
    changed(case_without_drops(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                refusal.reason.contains("operation not supported for dtype")
                    && refusal.reason.contains("is_not_nan")
            })
        })
    })
}

/// The case with each window made a fill of nulls forward, which gives as many values as it
/// follows and leaves what it follows as it is.
fn case_without_windows(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        is(call, "Expr.over")
            .then(|| checked_call(dageist_catalog::entry("Expr.forward_fill")?, Vec::new()).ok())
            .flatten()
    })
}

/// How often the case without its explodes is run again: which of two failures of a query plan
/// Polars names depends on which thread gets there first.
pub const RUNS: usize = 8;

/// Whether the call is a `clip` that has a bound, or a replacement that lists values, which
/// Polars casts to the dtype of what the call follows.
fn has_a_bound(call: &Call) -> bool {
    (is(call, "Expr.clip")
        && ["lower_bound", "upper_bound"]
            .iter()
            .any(|bound| call.argument(bound).is_some()))
        || ["old", "new"]
            .iter()
            .any(|value| is_a_replaced_value(call, value) && call.argument(value).is_some())
}

/// Whether the call is a `clip` that has a bound which holds an aggregate. An aggregate gives a
/// scalar, which is there when the table has no rows. A column has no values there.
fn is_a_clip_bounded_by_an_aggregate(call: &Call) -> bool {
    is(call, "Expr.clip")
        && operands(call)
            .into_iter()
            .any(|(_, bound)| any_call(bound, &is_a_scalar_method))
}

/// Whether the expression is a column and nothing else, which holds the sample's rows.
fn is_a_bare_column(expression: &Expression) -> bool {
    expression.methods().is_empty()
        && matches!(expression.root(), Root::Call(call) if is(call, "polars.col"))
}

/// The parameters of the call that hold an expression that is not a bare column: one that may hold
/// other values than the sample's rows.
fn computed(call: &Call, parameters: &[&str]) -> Vec<String> {
    parameters
        .iter()
        .filter(|parameter| {
            matches!(call.argument(parameter), Some(Value::Expression(expression)) if !is_a_bare_column(expression))
        })
        .map(|parameter| (*parameter).to_owned())
        .collect()
}

/// The parameters of a `clip` that hold a bound, and of a `str` method that holds a count of
/// characters, that is not a bare column.
fn computed_values_cast(call: &Call) -> Vec<String> {
    if is(call, "Expr.clip") {
        computed(call, &["lower_bound", "upper_bound"])
    } else {
        let counts = counts_of(call);
        computed(call, &counts)
    }
}

/// Whether the call is a `clip` with a bound, or a `str` method with a count of characters, that is
/// not a bare column: one that may hold other values than the sample's rows.
fn has_a_bound_of_its_own(call: &Call) -> bool {
    !computed_values_cast(call).is_empty()
}

/// The case with the computed bounds of every `clip` undone, and the computed counts of characters
/// of every `str` method made the integer 1, which are the bounds and the counts that hold values
/// of their own; a bound or a count that is a bare column stays.
fn case_without_computed_bounds(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        let computed = computed_values_cast(call);
        if computed.is_empty() {
            return None;
        }
        let clipped = is(call, "Expr.clip");
        let one = the_integer_one()?;
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .filter(|given| !(clipped && computed.iter().any(|name| name == given.parameter())))
            .map(|given| {
                if !clipped && computed.iter().any(|name| name == given.parameter()) {
                    (given.parameter(), Value::Expression(one.clone()))
                } else {
                    (given.parameter(), given.value().clone())
                }
            })
            .collect();
        checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
    })
}

/// Whether the tables still refuse a failed cast at a `clip` once its computed bounds are undone:
/// the refusal is then a bare column's, which holds the sample's rows as the tables measured it,
/// and no bound with values of its own is why. The tables are asked and Polars is not.
fn the_bare_bounds_alone_are_refused(case: &Case) -> bool {
    case_without_computed_bounds(case).is_some_and(|control| match predict(&control).verdict {
        Verdict::Refuses(refused) => {
            refused.stage == Some(TableStage::Execution)
                && is_a_failed_cast_of_a_dtype(&refused.reason)
                && locate(&control, &refused.location)
                    .call
                    .is_some_and(|call| is(call, "Expr.clip") || is_a_count_of_characters(call))
        }
        _ => false,
    })
}

/// The cast of the value of a literal to its dtype, which the step engine builds a literal given a
/// dtype as, strictly, as Python's `lit` does; `None` where the call is no literal, or has no
/// dtype.
fn cast_of_a_literal(
    call: &Call,
) -> Option<polars::prelude::PolarsResult<polars::prelude::Series>> {
    use polars::prelude::{NamedFrom, Series};
    if !is(call, "polars.lit") {
        return None;
    }
    let (Some(value), Some(Value::Dtype(dtype))) = (call.argument("value"), call.argument("dtype"))
    else {
        return None;
    };
    let name = "literal".into();
    let series = match value {
        Value::Integer(number) => Series::new(name, [*number]),
        Value::Float(number) => Series::new(name, [*number]),
        Value::String(string) => Series::new(name, [string.as_str()]),
        Value::Boolean(Some(boolean)) => Series::new(name, [*boolean]),
        Value::Boolean(None) => Series::new_null(name, 1),
        _ => return None,
    };
    Some(try_to_polars_dtype(dtype.as_dtype()).and_then(|native| series.strict_cast(&native)))
}

/// Whether the call is a literal given a dtype that its value does not cast to.
fn is_a_literal_that_does_not_cast(call: &Call) -> bool {
    cast_of_a_literal(call).is_some_and(|cast| cast.is_err())
}

/// The case with each literal whose value does not cast to its dtype made `1` of the dtype, which
/// the dtypes of the document hold.
fn case_with_casting_literals(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is_a_literal_that_does_not_cast(call) {
            return None;
        }
        let dtype = call.argument("dtype")?.clone();
        checked_call(
            dageist_catalog::entry("polars.lit")?,
            vec![("value", Value::Integer(1)), ("dtype", dtype)],
        )
        .ok()
    })
}

/// Whether Polars refuses the case for a failed cast or a cast it does not support still
/// when every literal casts to its dtype: the literal that did not is then no cause of it.
fn refused_for_a_failed_cast_with_casting_literals(case: &Case) -> Option<bool> {
    changed(case_with_casting_literals(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                is_a_failed_cast(&refusal.reason) || refusal.reason.starts_with("casting from ")
            })
        })
    })
}

/// Whether the reason is that a dtype could not be cast to another, in Polars' words for a
/// failed cast of values or of a list's type.
fn is_a_failed_cast_of_a_dtype(reason: &str) -> bool {
    is_a_failed_cast(reason) || reason.starts_with("cannot cast ")
}

/// Whether Polars refused a literal that it casts at schema resolution. At schema resolution it
/// casts a scalar that it can fold, but it casts a column at execution. Such a refusal names the
/// scalar that the literal is, and its stage is the schema.
fn is_a_literal_that_failed_to_cast(refusal: &Refusal) -> bool {
    refusal.stage == Stage::Schema && refusal.reason.contains("failed in column 'scalar'")
}

/// Whether the reason is that of a value that could not be cast: Polars' words for it, which
/// name the dtypes.
fn is_a_failed_cast(reason: &str) -> bool {
    reason.starts_with("conversion from `") && reason.contains("` failed")
}

/// Whether Polars refuses the case for a failed cast still when no `clip` has a bound: the
/// bound is then no cause of it. Which of two failures of a query plan Polars names depends on
/// which thread gets there first, so the case is run again.
fn refused_for_a_failed_cast_without_bounds(case: &Case) -> Option<bool> {
    changed(case_without_bounds(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                has_no_location(&refusal) && is_a_failed_cast(&refusal.reason)
            })
        })
    })
}

/// Whether the reason is how Polars refuses a replacement that lists the values of a column, given
/// the values of a group. One form names a pattern for each row. Another names an output of the
/// length of the column, not of what it follows. The last names the scalar that a window of a
/// scalar expected.
fn says_a_replacement_of_a_group_is_refused(reason: &str) -> bool {
    reason.contains("replacement pattern per row")
        || reason.contains("output length of `map`")
        || reason.contains("expected scalar for expr")
}

/// Whether the call is a replacement that lists what it replaces, or what replaces it, as the
/// values of a column.
fn is_a_replacement_of_columns(call: &Call) -> bool {
    matches!(call.entry_id(), "Expr.replace" | "Expr.replace_strict")
        && ["old", "new"].iter().any(|parameter| {
            matches!(
                call.argument(parameter),
                Some(Value::Expression(listed))
                    if any_call(listed, &|inside| is(inside, "polars.col"))
            )
        })
}

/// The case with what each replacement of columns lists made null literals, which every dtype
/// holds.
fn case_without_columns_in_replacements(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is_a_replacement_of_columns(call) {
            return None;
        }
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                if is_a_replaced_value(call, given.parameter()) {
                    let null = a_null_literal().expect("a null literal");
                    (given.parameter(), Value::Expression(null))
                } else {
                    (given.parameter(), given.value().clone())
                }
            })
            .collect();
        checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
    })
}

/// Whether Polars refuses the case for a pattern per row still when no replacement lists the values
/// of a column: the columns are then no cause of it. Which of two refusals of a query plan Polars
/// names depends on which thread gets there first, so the case is run again.
fn refused_for_a_pattern_per_row_without_columns(case: &Case) -> Option<bool> {
    changed(case_without_columns_in_replacements(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                has_no_location(&refusal)
                    && says_a_replacement_of_a_group_is_refused(&refusal.reason)
            })
        })
    })
}

/// Whether Polars refuses the case for lengths still when no window explodes: the
/// explode is then no cause of the refusal, which the rows' lengths are.
fn refused_for_lengths_without_explodes(case: &Case) -> Option<bool> {
    changed(case_without_explodes(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| has_no_location(&refusal) && is_lengths(&refusal.reason))
        })
    })
}

/// Whether the expression, or one inside it, has a method that Polars folds into a null which
/// another method follows: what follows is executed on a null, which the tables do not know. A fold
/// that ends an expression leaves a null literal, which is a literal's.
fn holds_a_fold_before_a_method(expression: &Expression) -> bool {
    let count = expression.methods().len();
    (0..count.saturating_sub(1)).any(|at| is_a_fold_at(expression, at))
        || std::iter::once(expression.root())
            .filter_map(|root| match root {
                Root::Call(call) => Some(call),
                Root::Input(_) | Root::Hole => None,
            })
            .chain(expression.methods())
            .any(|call| {
                operands(call)
                    .into_iter()
                    .any(|(_, inside)| holds_a_fold_before_a_method(inside))
            })
}

/// Whether the method at `at` of the expression is one that Polars folds into a null. One case is a
/// comparison or an arithmetic given the null literal. The other is the first method, where it
/// carries nulls and the root is the null literal.
fn is_a_fold_at(expression: &Expression, at: usize) -> bool {
    let Some(method) = expression.methods().get(at) else {
        return false;
    };
    compares_with_a_null(method)
        || (at == 0
            && carries_nulls(method.entry_id())
            && matches!(expression.root(), Root::Call(root)
                if is(root, "polars.lit") && matches!(root.argument("value"), Some(Value::Boolean(None)))))
}

/// The call with every method that Polars folds into a null left out, in the call and in the
/// expressions it holds: what followed each is then given what the call followed.
fn call_without_folds(call: &Call) -> Option<Call> {
    fn value(held: &Value) -> Option<Value> {
        Some(match held {
            Value::Expression(inner) => Value::Expression(expression(inner)?),
            Value::List(items) => Value::List(items.iter().map(value).collect::<Option<Vec<_>>>()?),
            Value::Pairs(pairs) => Value::Pairs(
                pairs
                    .iter()
                    .map(|(key, entry)| Some((value(key)?, value(entry)?)))
                    .collect::<Option<Vec<_>>>()?,
            ),
            other => other.clone(),
        })
    }
    fn expression(held: &Expression) -> Option<Expression> {
        // A fold whose receiver is the null literal leaves the other operand in its place.
        let (root, rest) = match (held.root(), held.methods().first()) {
            (Root::Call(_), Some(first))
                if is_a_fold_at(held, 0) && !compares_with_a_null(first) =>
            {
                let others = operands(first);
                let [(_, other)] = others.as_slice() else {
                    return None;
                };
                let other = expression(other)?;
                let mut methods = other.methods().to_vec();
                methods.extend(held.methods()[1..].iter().cloned());
                (other.root().clone(), methods)
            }
            (Root::Call(start), _) => (
                Root::Call(call_without_folds(start)?),
                held.methods().to_vec(),
            ),
            (other, _) => (other.clone(), held.methods().to_vec()),
        };
        let methods = rest
            .iter()
            .filter(|method| !compares_with_a_null(method))
            .map(call_without_folds)
            .collect::<Option<Vec<_>>>()?;
        checked_expression(root, methods).ok()
    }
    let given = call
        .arguments()
        .iter()
        .map(|given| Some((given.parameter(), value(given.value())?)))
        .collect::<Option<Vec<_>>>()?;
    checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
}

/// The case with every call that Polars folds into a null left out.
fn case_without_folds(case: &Case) -> Option<Case> {
    let step = &case.document.steps()[0];
    let rebuilt = step_made(step, &call_without_folds)?;
    Some(Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document: Document::new(vec![rebuilt]).ok()?,
    })
}

/// Whether Polars refuses the case, with every call that it folds into a null left out, for the
/// reason the tables gave: where it has a location, it lies inside the expression that holds the
/// refused subexpression. `None` where nothing is folded, which the case itself is.
fn refused_without_folds(case: &Case, refused: &Refused) -> Option<bool> {
    let locus = locate(case, &refused.location);
    let within = locus.locations.first()?;
    changed(case_without_folds(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                same_reason(&refused.source, &refused.reason, &refusal.reason)
                    && refusal
                        .location
                        .as_ref()
                        .is_none_or(|location| location.path().starts_with(within.path()))
            })
        })
    })
}

/// The expressions whose root is a literal and that the limit is about at the location the tables
/// refused. They are the expression the call is at and an argument the call is given. Where the
/// tables refused at execution, they are also an expression that holds the location in an argument
/// of a call after the literal. What such a call is given, at any depth, has a scalar beside it,
/// which Polars broadcasts. No expression in a pivot's aggregate, which reads no column to stand in
/// for a literal.
fn literal_causes<'a>(case: &'a Case, refused: &Refused, pivot: bool) -> Vec<LiteralCause<'a>> {
    if pivot {
        return Vec::new();
    }
    let locus = locate(case, &refused.location);
    let mut found: Vec<LiteralCause<'a>> = Vec::new();
    let mut add = |cause: LiteralCause<'a>| {
        if !found.iter().any(|known| known.location == cause.location) {
            found.push(cause);
        }
    };
    if let (Some(expression), Some(location)) = (locus.expression, locus.locations.last())
        && root_is_a_literal(expression)
    {
        add(LiteralCause {
            location: location.clone(),
            expression,
        });
    }
    if let Some(call) = locus.call {
        operand_causes(call, &refused.location, pivot)
            .into_iter()
            .for_each(&mut add);
    }
    if refused.stage == Some(TableStage::Execution) {
        for ((holder, reach), location) in
            locus.inside.iter().zip(&locus.reach).zip(&locus.locations)
        {
            if matches!(reach, Reach::Operand(_)) && root_is_a_literal(holder) {
                add(LiteralCause {
                    location: location.clone(),
                    expression: holder,
                });
            }
        }
    }
    found
}

/// What Polars' refusal of the case with columns for the literals must match for the literals to
/// be why it allows the case as it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Matching {
    /// The reason the tables gave.
    Reason,
    /// The reason the tables gave, or the call they refused: a literal that makes Polars skip a
    /// call may be one that the call is refused for in the words of the tables, or one that
    /// the arguments are refused for where Polars evaluates them.
    ReasonOrCall,
    /// The call the tables refused, where Polars locates its refusal, and any refusal of the rows:
    /// a call that is given two values that the tables refuse is refused by Polars for either,
    /// and which it names is not the tables' to say.
    Call,
}

/// Whether Polars refuses the case for the tables' reason when each of `causes` is
/// a column of its dtype and nothing else is changed. Polars allows the case as it
/// is, so a refusal is of what the literals were; the tables are then right about a
/// column, and the literal is why Polars differs. A case run again that Polars
/// allows still, or refuses for another reason, shows no such thing: the subexpression is
/// skipped or the tables are wrong about the column as well, which no literal
/// explains. `false` where a literal has no class to stand in with.
///
/// `matching` says what Polars' refusal must match.
fn refused_with_columns(
    causes: &[LiteralCause<'_>],
    case: &Case,
    refused: &Refused,
    observed: &Observed,
    matching: Matching,
) -> bool {
    // Every literal a column, and then each alone, for a call given two literals that the tables
    // refuse may be refused by Polars for the one and not the other once both are columns.
    let alone: Vec<&[LiteralCause<'_>]> = if causes.len() > 1 {
        causes.chunks(1).collect()
    } else {
        Vec::new()
    };
    std::iter::once(causes)
        .chain(alone)
        .any(|standing| refused_with_these_columns(standing, case, refused, observed, matching))
}

fn refused_with_these_columns(
    causes: &[LiteralCause<'_>],
    case: &Case,
    refused: &Refused,
    observed: &Observed,
    matching: Matching,
) -> bool {
    let Some(classes) = causes
        .iter()
        .map(|cause| class_of(cause, observed))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let standing: Vec<&Expression> = causes.iter().map(|cause| cause.expression).collect();
    let Some((control, other_as_left)) = control_with_columns(case, refused, &standing) else {
        return false;
    };
    let Some(tables) = Tables::standing(other_as_left, &classes) else {
        return false;
    };
    (0..RUNS).any(|_| {
        observe_probe(&control, tables)
            .refusal
            .is_some_and(|refusal| match matching {
                // The two engines word the refusal of a comparison of two series of dtypes it
                // cannot compare differently, and a literal control runs in the other.
                Matching::Reason => {
                    same_reason(&refused.source, &refused.reason, &refusal.reason)
                        || is_the_same_comparison(&refused.reason, &refusal.reason)
                }
                Matching::ReasonOrCall => {
                    same_reason(&refused.source, &refused.reason, &refusal.reason)
                        || is_the_same_comparison(&refused.reason, &refusal.reason)
                        || refusal.location.as_ref().is_none_or(|location| {
                            *location == refused.location
                                || location.path().starts_with(refused.location.path())
                        })
                }
                // A refusal of the rows has no location, and a refusal that has one is at the call,
                // or in what the call is given, which a literal that the call follows makes Polars
                // skip with the call.
                Matching::Call => refusal.location.as_ref().is_none_or(|location| {
                    *location == refused.location
                        || location.path().starts_with(refused.location.path())
                }),
            })
    })
}

/// The case run again with the literals in `standing` as columns, and whether it
/// reads the other table. A join's key must be elementwise, which a column beside
/// an aggregate is not and a literal is, so Polars refusing the key for that is of
/// the position and not of the call the tables refused. Unless the tables refused
/// the position, the key that holds the literals is then the only item of a
/// `select`, which Polars evaluates as the column it is.
fn control_with_columns(
    case: &Case,
    refused: &Refused,
    standing: &[&Expression],
) -> Option<(Case, bool)> {
    let step = &case.document.steps()[0];
    let key_of_a_join = match (
        is(step.call(), "LazyFrame.join") && !refused.reason.contains("elementwise"),
        refused.location.path().first(),
    ) {
        (true, Some(Segment::Parameter(name)))
            if ["on", "left_on", "right_on"].contains(&name.as_str()) =>
        {
            locate(case, &refused.location)
                .top
                .map(|key| (key, name == "right_on"))
        }
        _ => None,
    };
    let (call, other_as_left) = match key_of_a_join {
        Some((key, other_as_left)) => (
            checked_call(
                dageist_catalog::entry("LazyFrame.select")?,
                vec![(
                    "exprs",
                    Value::List(vec![Value::Expression(expression_with_columns(
                        key, standing, 0,
                    )?)]),
                )],
            )
            .ok()?,
            other_as_left,
        ),
        None => (call_with_columns(step.call(), standing, 0)?, false),
    };
    let rebuilt = Step::new(step.id().clone(), call).ok()?;
    Some((
        Case {
            receiver: case.receiver,
            argument: case.argument,
            structs: case.structs.clone(),
            document: Document::new(vec![rebuilt]).ok()?,
        },
        other_as_left,
    ))
}

/// The class that Polars' name for a dtype, as its objections spell it, stands for.
fn class_of_polars_name(name: &str) -> Option<Representative> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "i8" | "int8" => Representative::Int8,
        "i16" | "int16" => Representative::Int16,
        "i32" | "int32" => Representative::Int32,
        "i64" | "int64" => Representative::Int64,
        "u8" | "uint8" => Representative::UInt8,
        "u16" | "uint16" => Representative::UInt16,
        "u32" | "uint32" => Representative::UInt32,
        "u64" | "uint64" => Representative::UInt64,
        "f32" | "float32" => Representative::Float32,
        "f64" | "float64" => Representative::Float64,
        "bool" | "boolean" => Representative::Boolean,
        "str" | "string" => Representative::String,
        "date" => Representative::Date,
        "time" => Representative::Time,
        _ => return None,
    })
}

/// The dtypes that Polars' objection to a bitwise call names, which are the receiver's and the
/// argument's: `^ not allowed on date and i8`, or `| on Boolean and Int64 is not supported`.
fn dtypes_of_a_bitwise_objection(reason: &str) -> Option<(Representative, Representative)> {
    let symbol = reason
        .chars()
        .next()
        .filter(|symbol| "^|&".contains(*symbol))?;
    let rest = reason[symbol.len_utf8()..].trim_start();
    let named = rest
        .strip_prefix("not allowed on ")
        .or_else(|| {
            rest.strip_prefix("on ")
                .and_then(|rest| rest.strip_suffix(" is not supported"))
        })
        .or_else(|| {
            rest.strip_prefix("on ")
                .and_then(|rest| rest.split(" is not supported").next())
        })?;
    let (receiver, argument) = named.split_once(" and ")?;
    Some((
        class_of_polars_name(receiver)?,
        class_of_polars_name(argument)?,
    ))
}

/// `call` with every expression it is given a column that stands in for it, the first for the
/// second dtype of the objection and so on, and how many there are.
fn call_on_stand_ins(call: &Call) -> Option<Call> {
    fn columns_in(value: &Value, next: &mut usize) -> Option<Value> {
        Some(match value {
            Value::Expression(_) => {
                *next += 1;
                let name = checked_call(
                    dageist_catalog::entry("polars.col")?,
                    vec![("name", Value::Columns(vec![stand_in_column(*next)]))],
                )
                .ok()?;
                Value::Expression(checked_expression(Root::Call(name), Vec::new()).ok()?)
            }
            Value::List(items) => Value::List(
                items
                    .iter()
                    .map(|item| columns_in(item, next))
                    .collect::<Option<Vec<_>>>()?,
            ),
            other => other.clone(),
        })
    }
    let mut next = 0;
    let given = call
        .arguments()
        .iter()
        .map(|given| Some((given.parameter(), columns_in(given.value(), &mut next)?)))
        .collect::<Option<Vec<_>>>()?;
    checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
}

/// Whether Polars refuses the refused call as a select does, on columns of the two dtypes that
/// the tables' objection names, for the objection the tables gave and at the call: the call is then
/// one that select refuses for those dtypes, so the join key is why Polars allows it. A key that
/// holds another call that select refuses, or a call whose dtypes select accepts, is no cause.
fn refused_on_columns_as_a_select(case: &Case, refused: &Refused) -> bool {
    let Some((receiver, argument)) = dtypes_of_a_bitwise_objection(&refused.reason) else {
        return false;
    };
    let Some(method) = locate(case, &refused.location).call else {
        return false;
    };
    let (Some(on_columns), Some(entry), Some(tables)) = (
        call_on_stand_ins(method),
        dageist_catalog::entry("LazyFrame.select"),
        Tables::standing(false, &[receiver, argument, argument]),
    ) else {
        return false;
    };
    let Ok(root) = checked_call(
        dageist_catalog::entry("polars.col").expect("an entry"),
        vec![("name", Value::Columns(vec![stand_in_column(0)]))],
    ) else {
        return false;
    };
    let Ok(expression) = checked_expression(Root::Call(root), vec![on_columns]) else {
        return false;
    };
    let step = &case.document.steps()[0];
    let Ok(select) = checked_call(
        entry,
        vec![("exprs", Value::List(vec![Value::Expression(expression)]))],
    ) else {
        return false;
    };
    let Ok(rebuilt) = Step::new(step.id().clone(), select) else {
        return false;
    };
    let Ok(document) = Document::new(vec![rebuilt]) else {
        return false;
    };
    let control = Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document,
    };
    let at = Location::of_step(0, Some(step.id().clone()))
        .then(Segment::Parameter("exprs".to_owned()))
        .then(Segment::Item(0))
        .then(Segment::Method(0));
    (0..RUNS).any(|_| {
        observe_probe(&control, tables)
            .refusal
            .is_some_and(|refusal| {
                same_reason(&refused.source, &refused.reason, &refusal.reason)
                    && refusal
                        .location
                        .as_ref()
                        .is_none_or(|location| *location == at)
            })
    })
}

/// Whether the limit is why the tables and Polars disagree.
fn applies(
    limit: Limit,
    case: &Case,
    disagreement: &Disagreement,
    prediction: &Prediction,
    observed: &Observed,
) -> bool {
    let step = case.document.steps()[0].call();
    let pivot = is(step, "LazyFrame.pivot");
    // What a group by evaluates on the values of each group, as a pivot's aggregate is.
    let grouped = !case.document.steps()[0].methods().is_empty();
    // What the step is given, and what the calls after a group by are given, which the controls of
    // the limits rebuild alike.
    let held: Vec<(&str, &Expression)> = operands(step)
        .into_iter()
        .chain(case.document.steps()[0].methods().iter().flat_map(operands))
        .collect();
    let explodes_in = |expression: &Expression| any_call(expression, &has_explode);
    match (limit, disagreement) {
        (Limit::AnExplodeChangesTheLengths, Disagreement::PolarsRefuses(refusal)) => {
            // The explode is the cause where Polars stops refusing for lengths when
            // no window explodes.
            has_no_location(refusal)
                && is_lengths(&refusal.reason)
                && held.iter().any(|(_, held)| explodes_in(held))
                && refused_for_lengths_without_explodes(case) == Some(false)
        }
        (Limit::AnExplodeChangesTheLengths, Disagreement::PolarsAllows(refused)) => {
            // An `explode` changes the rows that the calls after it are given, which Polars refuses
            // with a reason about lengths.
            is_lengths(&refused.reason) && {
                let locus = locate(case, &refused.location);
                locus
                    .inside
                    .iter()
                    .zip(&locus.reach)
                    .any(|(holder, reach)| reached_by_an_explode(holder, *reach))
            }
        }
        (Limit::TheLengthsOfTheRows, Disagreement::PolarsRefuses(refusal)) => {
            // The rows' lengths are the cause where no window explodes, or Polars
            // refuses for lengths still when none does, and no drop is the cause either.
            has_no_location(refusal)
                && is_lengths(&refusal.reason)
                // A sample refused for what it follows is a shape error of Polars too, whose cause
                // is the sample's own limit.
                && !says_a_sample_is_beyond_what_it_follows(&refusal.reason)
                && (!held.iter().any(|(_, held)| explodes_in(held))
                    || refused_for_lengths_without_explodes(case) == Some(true))
                && (!held.iter().any(|(_, held)| any_call(held, &is_a_drop))
                    || refused_for_lengths_without_drops(case) == Some(true))
        }
        (Limit::AReplacementOfAnAggregateInAWindowKey, Disagreement::PolarsRefuses(refusal)) => {
            // The window and the many values are the cause where Polars stops refusing the lengths
            // once each value is a string, and once no call is a window.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && refusal.reason.contains(A_VALUE_OF_ANOTHER_LENGTH)
                && held.iter().any(|(_, held)| {
                    any_call(held, &|call| is(call, "Expr.over"))
                        && any_call(held, &is_a_string_replacement)
                })
                && refused_for_another_length_with_string_values(case) == Some(false)
                && refused_for_another_length_without_windows(case) == Some(false)
        }
        (Limit::ADatetimeBeyondTheRangeOfATimeUnit, Disagreement::PolarsRefuses(refusal)) => {
            // The unit is the cause where Polars stops refusing the cast once each cast is to
            // milliseconds.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && is_a_failed_cast_to_nanoseconds(&refusal.reason)
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_a_cast_to_nanoseconds))
                && refused_for_nanoseconds_with_milliseconds(case) == Some(false)
        }
        (Limit::ADateComponentThatDependsOnTheRows, Disagreement::PolarsRefuses(refusal)) => {
            // The subexpression is the cause where Polars stops refusing the components once each
            // subexpression is the integer `1`, which every subexpression takes.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && is_a_refusal_of_a_date_component(&refusal.reason)
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_given_a_date_component))
                && refused_for_a_date_component_with_ones(
                    case,
                    if is_a_refusal_of_the_components_of_a_date(&refusal.reason) {
                        is_a_refusal_of_the_components_of_a_date
                    } else {
                        is_a_failed_cast
                    },
                ) == Some(false)
        }
        (Limit::ADateComponentThatDependsOnTheRows, Disagreement::PolarsAllows(refused)) => {
            // The values of the column the tables measured are the cause where two things hold. The
            // tables stop refusing the case once each subexpression is the integer `1`. Polars
            // refuses it for the reason the tables gave, with each subexpression made a value that
            // no subexpression takes. That shows that it evaluates the subexpression and does not
            // skip it. The value is day 0 for the invalid components, and a non-numeric string for
            // a failed cast of a string.
            refused.stage == Some(TableStage::Execution)
                && locate(case, &refused.location)
                    .call
                    .is_some_and(is_given_a_date_component)
                && if is_a_refusal_of_the_components_of_a_date(&refused.reason) {
                    the_tables_stop_refusing_the_components_as_ones(
                        case,
                        is_a_refusal_of_the_components_of_a_date,
                    ) && refused_for_a_component_with(
                        case,
                        Value::Boolean(Some(false)),
                        is_a_refusal_of_the_components_of_a_date,
                    ) == Some(true)
                } else if is_a_failed_cast_of_a_string(&refused.reason)
                    && locate(case, &refused.location)
                        .call
                        .is_some_and(is_given_only_literals_one_a_string)
                {
                    the_tables_stop_refusing_the_components_as_ones(
                        case,
                        is_a_failed_cast_of_a_string,
                    ) && refused_for_a_string_component_as_x(case, is_a_failed_cast_of_a_string)
                        == Some(true)
                } else {
                    false
                }
        }
        (Limit::AFormatPolarsInfersInAJoinKey, Disagreement::PolarsRefuses(refusal)) => {
            // The inferred format is the cause where Polars stops refusing the key once each
            // cast is given one.
            is(step, "LazyFrame.join")
                && has_no_location(refusal)
                && refusal.stage == Stage::Schema
                && is_a_key_that_is_not_elementwise(&refusal.reason)
                && keys(case, true)
                    .iter()
                    .any(|(_, key)| any_call(key, &is_a_parse_given_no_format))
                && refused_for_an_inferred_format(case) == Some(false)
        }
        (Limit::AFormatTheDtypeCannotWrite, Disagreement::PolarsRefuses(refusal)) => {
            // The format is the cause where Polars stops refusing the dtype once each format is
            // `iso`, which every dtype takes.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && is_a_format_refusal(&refusal.reason)
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_a_writing_with_a_format))
                && refused_for_a_format_with_iso(case) == Some(false)
        }
        (
            Limit::ALiteralStringBesideManyReplacementValues,
            Disagreement::PolarsRefuses(refusal),
        ) => {
            // The literal is the cause where Polars stops refusing the empty table once the
            // string of each replacement is a column.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && refusal.reason.contains(A_VALUE_OF_ANOTHER_LENGTH)
                && held
                    .iter()
                    .any(|(_, held)| holds_a_replacement_of_a_literal(held))
                && refused_for_a_value_of_another_length_with_columns(case) == Some(false)
        }
        (Limit::AHavingPredicateOfNulls, Disagreement::RuleRefuses(refused)) => {
            // The null is the cause where the predicate, run in the group by of the case, finds
            // no value that is not null.
            matches!(&refused.source, Source::Rule(rule) if *rule == "having-casts-to-boolean")
                && is_null_in_every_group(case, &refused.location)
        }
        (Limit::AShareOutsideZeroToOne, Disagreement::PolarsRefuses(refusal)) => {
            // The share is the cause where Polars names it: nothing else says a quantile should be
            // between 0 and 1.
            refusal.stage == Stage::Schema
                && refusal
                    .reason
                    .contains("quantile` should be between 0.0 and 1.0")
                && std::iter::once(case.document.steps()[0].call())
                    .chain(case.document.steps()[0].methods())
                    .any(|call| matches!(call.entry_id(), "LazyGroupBy.quantile"))
        }
        (Limit::AReplacementOfMoreThanTheFirstMatch, Disagreement::PolarsRefuses(refusal)) => {
            // The count is the cause where Polars stops refusing it once each replacement is
            // given none, which is the first match.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && refusal.reason.contains(A_COUNT_OF_A_REPLACEMENT)
                && held.iter().any(|(_, held)| {
                    any_call(held, &|call| {
                        is(call, "Expr.str.replace")
                            && matches!(call.argument("n"), Some(Value::Integer(count)) if *count > 1)
                    })
                })
                && refused_for_a_count_without_counts(case) == Some(false)
        }
        (Limit::AReplacementOfEveryMatchGivenANullValue, Disagreement::PolarsRefuses(refusal)) => {
            // The value is the cause where Polars stops refusing it as null once the value of
            // each replacement of every match is a string.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && refusal.reason.contains(A_NULL_VALUE_OF_A_REPLACEMENT)
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &replaces_every_match))
                && refused_for_a_null_value_with_string_values(case) == Some(false)
        }
        (Limit::AStrictReplacementGivenNoDefault, Disagreement::PolarsRefuses(refusal)) => {
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                // Of an empty table, what it lists to replace is empty. Polars then gives back what
                // it follows, whatever dtype it was asked for. For this reason, what follows is
                // refused in words of its own.
                && (is_a_strict_replacement_refusal(&refusal.reason)
                    || refusal.stage == Stage::Empty)
                && held.iter().any(|(_, held)| {
                    any_call(held, &|call| {
                        is(call, "Expr.replace_strict") && call.argument("default").is_none()
                    })
                })
                && refused_for_an_incomplete_mapping_with_defaults(case, &refusal.reason) == Some(false)
        }
        (Limit::AReplacementOfColumnsInAWindow, Disagreement::PolarsRefuses(refusal)) => {
            // The columns are the cause where Polars stops refusing for a pattern per row once
            // what each replacement lists is a null literal.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && says_a_replacement_of_a_group_is_refused(&refusal.reason)
                && held.iter().any(|(_, held)| {
                    any_call(held, &|call| is(call, "Expr.over"))
                        && any_call(held, &is_a_replacement_of_columns)
                })
                && refused_for_a_pattern_per_row_without_columns(case) == Some(false)
        }
        (Limit::ADropChangesTheLengths, Disagreement::PolarsRefuses(refusal)) => {
            // The drop is the cause where Polars stops refusing for lengths once no call drops.
            // What a replacement is given to replace by must be as many as what it replaces, which
            // a drop makes fewer where the rows hold a null: that is a refusal about lengths here
            // and is not one for the rows' own, which the drop's control shows.
            has_no_location(refusal)
                && (is_lengths(&refusal.reason) || is_a_replacement_count(&refusal.reason))
                && held.iter().any(|(_, held)| any_call(held, &is_a_drop))
                && refused_for_lengths_without_drops_as(case, &refusal.reason) == Some(false)
        }
        (Limit::ALiteral, Disagreement::PolarsAllows(refused)) => {
            // The literal is the cause where Polars refuses the case for the tables'
            // reason once each literal that could be is a column of its dtype.
            let causes = literal_causes(case, refused, pivot);
            // A call that is given values that the tables refuse apart, as a replacement is given
            // what it replaces and what replaces it, and an interval its two bounds, is refused
            // by Polars for any of them once they are columns, and which it names is not the
            // tables' to say. An interval names the comparison of its `closed` too, which the
            // tables measured with the default.
            // What follows the null literal is folded with it, and so is what the call after it is
            // given. For this reason, a column instead of it reaches the call or what the call is
            // given.
            let locus = locate(case, &refused.location);
            let by_values = locus.call.is_some_and(|call| {
                matches!(
                    call.entry_id(),
                    "Expr.replace" | "Expr.replace_strict" | "Expr.is_between" | "Expr.is_close"
                )
            });
            let after_the_null_literal = locus.call.is_some_and(|call| {
                matches!(
                    call.entry_id(),
                    "Expr.eq" | "Expr.ne" | "Expr.gt" | "Expr.ge" | "Expr.lt" | "Expr.le"
                )
            }) && locus.expression.zip(locus.index).is_some_and(
                |(expression, at)| {
                    at == 0
                        && matches!(expression.root(), Root::Call(root)
                        if is(root, "polars.lit")
                            && matches!(root.argument("value"), Some(Value::Boolean(None))))
                },
            );
            let matching = if by_values {
                Matching::Call
            } else if after_the_null_literal {
                Matching::ReasonOrCall
            } else {
                Matching::Reason
            };
            !causes.is_empty() && refused_with_columns(&causes, case, refused, observed, matching)
        }
        (Limit::AGroupAggregate, Disagreement::PolarsRefuses(refusal)) => {
            // A table with no rows has no groups, and the values of an
            // aggregate over none have no dtype.
            let of_nothing = refusal.stage == Stage::Empty
                && (refusal.reason.contains("not supported")
                    || refusal.reason.contains("got `null`")
                    || refusal.reason.contains("got null")
                    || refusal.reason.contains("` to `null` failed"));
            // A select parses the string a share is written as. The kernel that takes the values of
            // a group refuses it as not numeric.
            let a_string_share = has_no_location(refusal)
                && refusal.stage == Stage::Rows
                && refusal
                    .reason
                    .contains("expected expression of dtype 'numeric' for quantile")
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &|call| is(call, "Expr.quantile")));
            // What Polars refuses of the values of a group, but not of the column in a select, and
            // that no sibling limit holds. One is a replacement given a pattern for each row, which
            // the kernels of a group do not yet implement. Another is a count or an index of the
            // values of a group, cast for each group. The NaN of a group's kurtosis is one that
            // cannot be cast. The last is a replacement of strings given the values of a group as
            // its value, a list for each group. Polars refuses it for the lengths of its operands.
            let by_the_kernels = refusal.stage != Stage::Schema
                && (refusal.reason.contains("not yet implemented")
                    && refusal.reason.contains("replacement pattern per row")
                    || (has_no_location(refusal) && is_a_failed_cast(&refusal.reason))
                    || refusal.reason.contains("multivalue replacement")
                    || refusal.reason.contains("replacement value length")
                    || refusal.reason.contains("output length of `map`")
                    || refusal
                        .reason
                        .contains("the function should apply element-wise")
                    || refusal.reason.contains("expected scalar for expr"));
            pivot && (of_nothing || a_string_share)
                || grouped
                    && ((of_nothing || by_the_kernels) && refused_by_the_group_alone(case, refusal))
        }
        (Limit::AGroupAggregate, Disagreement::PolarsAllows(refused)) => {
            let frames = Frames::with_key(case.receiver, case.argument, &case.structs, None);
            // The kernels that take the values of a group accept what the ones of `select` refuse:
            // the tables refuse in the aggregate of a group, with the measure of `select`, and the
            // control is Polars refusing the expression for that objection as the item of a
            // `select` of the same frames, where it does not as the aggregate of a group.
            let in_a_group = grouped
                && is_in_a_call_after_the_group_by(&refused.location)
                && refused_alone_in_a_select(case, refused);
            // A pivot's aggregate reads no column to stand in a select, so what it is refused for
            // is the gate of the reasons Polars gives the tables.
            let in_a_pivot = pivot
                && [
                    "not supported for dtype",
                    "cannot compare",
                    "cannot perform",
                    "could not evaluate",
                    "casting from",
                    // A function that makes a `Duration` reads the dtype of each subexpression
                    // where a select resolves its schema.
                    "expected integer or float dtype",
                    "lengths don't match",
                    "must specify one field",
                    "cannot cast",
                    "with a replacement pattern per row",
                    "failed to determine supertype",
                    "cannot unpack series of type",
                    "must not contain duplicates",
                    "fill null strategy not yet supported",
                    "fill-null strategy",
                    SCHEMA_SAYS,
                ]
                .iter()
                .any(|words| refused.reason.contains(words))
                && locate(case, &refused.location).call.is_some();
            in_a_group
                || in_a_pivot
                // A replacement casts the values it lists, which are a pivot's literals, and a cast
                // casts a literal that it follows. A string that parses into the dtype casts, and
                // the sample's string, which the tables measured, does not.
                || (pivot
                    && is_a_failed_cast(&refused.reason)
                    && {
                        let locus = locate(case, &refused.location);
                        locus.call.is_some_and(|call| {
                            matches!(
                                call.entry_id(),
                                "Expr.replace" | "Expr.replace_strict"
                            ) || ((is(call, "Expr.cast")
                                // A skew and a kurtosis cast what they follow to a float, as
                                // a cast does.
                                || is(call, "Expr.skew")
                                || is(call, "Expr.kurtosis"))
                                && locus.expression.zip(locus.index).is_some_and(|(expression, at)| {
                                    root_is_a_literal(expression)
                                        || expression.methods()[..at].iter().any(compares_with_a_null)
                                        || locus.locations.last().is_some_and(|held| {
                                            gives_a_null_of_integers(
                                                prediction, expression, held, at,
                                            )
                                        })
                                        || (root_is_a_function_of_literals(expression)
                                            && casts_when_selected(&frames, expression, at + 1))
                                        // The string of a count or an index, which parses as it.
                                        || (is_a_failed_cast_of_a_string(&refused.reason)
                                            && (makes_a_string_of_a_count(&expression.methods()[..at])
                                                || is_a_date_written_as_digits(expression, at)
                                                || is_a_string_of_the_numeric_values_of_a_group(
                                                    &frames, step, expression, at,
                                                )))
                                        // The values of a column of nulls, which stay null.
                                        || leaves_nulls_of_a_column_of_nulls(
                                            &frames, step, expression, at,
                                        )
                                }))
                        })
                    })
        }
        (Limit::ANullComparisonInAKey, Disagreement::PolarsRefuses(refusal)) => {
            is(step, "LazyFrame.join")
                && has_no_location(refusal)
                && refusal.reason.contains("elementwise")
                && {
                    // Another key may be why Polars refuses the join. Such a key holds a running
                    // value, an aggregate or a window beside what is not a scalar. A key that is
                    // wholly a scalar is one Polars allows beside any other key that is
                    // elementwise.
                    let keys = keys(case, true);
                    let other_cause = |key: &Expression| {
                        !is_wholly_scalar(key, key.methods().len(), true)
                            && any_call(key, &|call| {
                                is_a_scalar_method(call)
                                    || matches!(
                                        call.entry_id(),
                                        "Expr.over"
                                            | "Expr.cum_sum"
                                            | "Expr.cum_max"
                                            | "Expr.cum_count"
                                    )
                            })
                    };
                    let frames =
                        Frames::with_key(case.receiver, case.argument, &case.structs, None);
                    keys.iter()
                        .any(|(_, key)| holds_a_null_comparison(key, &frames))
                        && keys
                            .iter()
                            .filter(|(_, key)| !holds_a_null_comparison(key, &frames))
                            .all(|(_, key)| !other_cause(key))
                }
        }
        (Limit::AShiftThatLeavesNulls, Disagreement::PolarsAllows(refused)) => {
            let locus = locate(case, &refused.location);
            let frames = Frames::with_key(case.receiver, case.argument, &case.structs, None);
            // What the call follows, or is given, is only nulls: as the rows of the sample,
            // followed through the calls that are known, say, or as Polars gives them
            // where what the call follows or is given is run alone on the left table.
            let on_the_left = !matches!(
                refused.location.path().first(),
                Some(Segment::Parameter(name)) if name == "right_on" || name == "aggregate_function"
            );
            refused.stage == Some(TableStage::Execution)
                && (locus
                    .expression
                    .zip(locus.index)
                    .is_some_and(|(expression, at)| {
                        leaves_only_nulls(&frames, expression, at, true)
                            || (on_the_left && gives_only_nulls(&frames, expression, at))
                    })
                    || locus.call.is_some_and(|call| {
                        operands(call).into_iter().any(|(_, operand)| {
                            leaves_only_nulls(&frames, operand, operand.methods().len(), false)
                                || (on_the_left
                                    && gives_only_nulls(&frames, operand, operand.methods().len()))
                        })
                    }))
        }
        (Limit::AScalarInAKey, Disagreement::PolarsAllows(refused)) => {
            // The key the tables refused is wholly a scalar.
            refused.reason.contains("elementwise")
                && locate(case, &refused.location).top.is_some_and(|top| {
                    keys(case, true)
                        .iter()
                        .any(|(_, key)| std::ptr::eq(*key, top))
                        && any_call(top, &is_a_scalar_method_or_a_null_literal)
                        && is_wholly_scalar(top, top.methods().len(), true)
                })
        }
        (Limit::AnOverflow, Disagreement::PolarsRefuses(refusal)) => {
            has_no_location(refusal) && refusal.reason.contains("with overflow")
        }
        (Limit::ANegativeExponent, Disagreement::PolarsRefuses(refusal)) => {
            // The rows hold the exponent. A table with no rows holds none to cast.
            has_no_location(refusal)
                && refusal.stage == Stage::Rows
                && refusal.reason.starts_with("conversion from `")
                && refusal.reason.contains("` to `u32` failed")
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_a_power_that_may_be_given_a_negative_value))
        }
        (Limit::ABaseThatIsNoBase, Disagreement::PolarsRefuses(refusal)) => {
            // The rows hold the string and the base; a table with no rows reads none. The refusal
            // is of the base: an invalid base, or a base that does not cast to a 32-bit integer. It
            // is not of the parsed string. A strict parse of a non-numeric string refuses that
            // string whatever the base is. Where the base is 10, Polars no longer refuses the case
            // so.
            has_no_location(refusal)
                && refusal.stage == Stage::Rows
                && (refusal
                    .reason
                    .contains("`to_integer` called with invalid base")
                    || refusal
                        .reason
                        .starts_with("conversion from `str` to `u32` failed"))
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_a_base_read_from_the_rows))
                && refused_with_a_base_of_ten(case, refusal) == Some(false)
        }
        (Limit::ACountNoIndexHolds, Disagreement::PolarsRefuses(refusal)) => {
            has_no_location(refusal)
                && refusal.stage == Stage::Rows
                && count_named(&refusal.reason).is_some_and(|named| {
                    held.iter().any(|(_, held)| {
                        any_call(held, &|call| is_a_count_no_index_holds(call, named))
                    }) && refused_with_valid_index_counts(case, named, refusal) == Some(false)
                })
        }
        (Limit::ALiteralThatDoesNotCast, Disagreement::PolarsRefuses(refusal)) => {
            // The refusal is of the schema, for the step is refused when it is built, and is a
            // failed cast or a cast that Polars does not support.
            refusal.stage == Stage::Schema
                && (is_a_failed_cast(&refusal.reason)
                    || refusal.reason.starts_with("casting from "))
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_a_literal_that_does_not_cast))
                && refused_for_a_failed_cast_with_casting_literals(case) == Some(false)
        }
        (Limit::ABitwiseCallOnANull, Disagreement::PolarsRefuses(refusal)) => {
            let reason = refusal.reason.as_str();
            let origin = Location::of_step(0, Some(case.document.steps()[0].id().clone()));
            let located = located_operands(step, &origin);
            let negated = reason.contains("dtype Null not supported in 'not' operation")
                && located
                    .iter()
                    .any(|(_, at, held)| negates_a_bitwise_call_on_a_null(prediction, held, at));
            let filtered = reason
                .contains("filter predicate must be of type `Boolean`, got `Null`")
                && is(step, "LazyFrame.filter")
                && located.iter().any(|(parameter, at, held)| {
                    *parameter == "predicates"
                        && gives_a_predicate_the_dtype_null(prediction, held, at)
                });
            has_no_location(refusal) && refusal.stage == Stage::Rows && (negated || filtered)
        }
        (Limit::ABitwiseCallInAJoinKey, Disagreement::PolarsAllows(refused)) => {
            // A bitwise call in one of the join's own keys, refused for the dtypes it names, which
            // select refuses the call on columns of too.
            is(step, "LazyFrame.join")
                && matches!(refused.location.path().first(), Some(Segment::Parameter(name))
                    if ["on", "left_on", "right_on"].contains(&name.as_str()))
                && locate(case, &refused.location)
                    .call
                    .is_some_and(is_a_bitwise_call)
                && refused_on_columns_as_a_select(case, refused)
        }
        (Limit::ADivisionByZero, Disagreement::PolarsRefuses(refusal)) => {
            // The rows hold the divisor, and so does the empty table, whose sum is zero.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Rows | Stage::Empty)
                && refusal.reason.contains("division by zero Decimal")
                && [case.receiver, case.argument].contains(&Representative::Decimal)
                && held.iter().any(|(_, held)| {
                    any_call(held, &|call| {
                        matches!(
                            call.entry_id(),
                            "Expr.truediv" | "Expr.floordiv" | "Expr.mod"
                        )
                    })
                })
        }
        (Limit::AValueBeyondADecimal, Disagreement::PolarsRefuses(refusal)) => {
            // The rows hold the values; a table with no rows holds none to fail.
            has_no_location(refusal)
                && refusal.stage == Stage::Rows
                && refusal
                    .reason
                    .starts_with("conversion from `u128` to `decimal[")
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &|call| is(call, "Expr.sub")))
        }
        (Limit::APanic, Disagreement::PolarsRefuses(refusal)) => {
            has_no_location(refusal)
                && is_panic(&refusal.reason)
                && !refusal.reason.contains("with overflow")
        }
        (Limit::APanic, Disagreement::PolarsAllows(refused)) => is_panic(&refused.reason),
        (
            Limit::ACountNoRowsChange,
            Disagreement::PolarsAllows(refused) | Disagreement::RuleRefuses(refused),
        ) => super::counts::is_a_count_no_rows_change(case, refused, prediction, observed),
        (
            Limit::SeveralCountsInOneItem,
            Disagreement::PolarsAllows(refused) | Disagreement::RuleRefuses(refused),
        ) => super::counts::is_a_count_among_counts(case, refused),
        (Limit::AStructTakenForAPredicate, Disagreement::PolarsAllows(refused)) => {
            matches!(refused.source, Source::Polars)
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_a_condition_of_a_compared_struct))
                && refused_when_the_predicates_are_true(case, refused) == Some(true)
        }
        (
            Limit::AJoinKeyPolarsDoesNotRun,
            Disagreement::PolarsAllows(refused) | Disagreement::RuleRefuses(refused),
        ) => {
            is(step, "LazyFrame.join")
                && matches!(
                    refused.source,
                    Source::Polars | Source::Rule("struct-arithmetic-needs-numbers")
                )
                && matches!(refused.location.path().first(),
                    Some(Segment::Parameter(name)) if ["on", "left_on", "right_on"].contains(&name.as_str()))
                && refused_when_the_join_keeps_the_left_rows(case, refused) == Some(true)
        }
        (Limit::AJsonOfANumberInAPivot, Disagreement::PolarsAllows(refused)) => {
            pivot
                && matches!(refused.source, Source::Polars)
                && refused.reason.starts_with("conversion from `str` to")
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &|call| is(call, "Expr.struct.json_encode")))
                && refused_for_a_cast_of_a_string_without_the_json(case) == Some(true)
        }
        (Limit::AJoinKeyDtype, Disagreement::PolarsRefuses(refusal)) => {
            is(step, "LazyFrame.join")
                && has_no_location(refusal)
                && refusal.reason.contains("datatypes of join keys")
                && refusal.reason.contains("decimal")
        }
        (Limit::AHiddenSchema, Disagreement::PolarsAllows(refused)) => {
            let locus = locate(case, &refused.location);
            let last = locus
                .inside
                .last()
                .map(|expression| expression.methods().len());
            refused.reason.starts_with(SCHEMA_SAYS)
                && (locus.inside.len() > 1
                    || locus.index.is_some_and(|at| Some(at + 1) != last)
                    // A sort key, a join's key and a filter's predicate are no output of the
                    // step, unless a probe of the call on a column in the position settles it,
                    // which is asked of a case the limits do not excuse.
                    || (matches!(
                        step.entry_id(),
                        "LazyFrame.sort" | "LazyFrame.join" | "LazyFrame.filter"
                    ) && settle_in_the_position(case, refused, prediction, observed).is_none()))
        }
        (Limit::ABoundTheDtypeCannotHold, Disagreement::PolarsRefuses(refusal)) => {
            // The rows hold the value, and so may a table with no rows, where an aggregate over no
            // rows, as the entropy, is a value of its own for the bound to be cast from. The bound
            // is the cause where Polars stops refusing for a failed cast when no `clip` has
            // one.
            has_no_location(refusal)
                && (refusal.stage == Stage::Rows
                    || (refusal.stage == Stage::Empty
                        && held
                            .iter()
                            .any(|(_, held)| any_call(held, &is_a_clip_bounded_by_an_aggregate))))
                && is_a_failed_cast(&refusal.reason)
                && held.iter().any(|(_, held)| any_call(held, &has_a_bound))
                && refused_for_a_failed_cast_without_bounds(case) == Some(false)
        }
        (Limit::ABoundWithValuesOfItsOwn, Disagreement::PolarsAllows(refused)) => {
            // A clip casts nothing but its bounds, and a `str` method its counts, so a failed cast
            // of the rows at the call is a bound's or a count's, and it is the one with values of
            // its own where it is no bare column and the tables do not refuse the call without it.
            refused.stage == Some(TableStage::Execution)
                && is_a_failed_cast_of_a_dtype(&refused.reason)
                && locate(case, &refused.location)
                    .call
                    .is_some_and(has_a_bound_of_its_own)
                // The computed bound is why where the tables allow the clip without it: a bare
                // bound that the tables refuse is refused as Polars refuses it.
                && !the_bare_bounds_alone_are_refused(case)
        }
        (Limit::ADropLeavesNoRows, Disagreement::PolarsAllows(refused)) => {
            // A drop of nulls on values that are all null leaves no rows. For a call that follows
            // such a drop in its expression, the target does not show its own comparison of schema
            // and rows.
            let locus = locate(case, &refused.location);
            refused.stage == Some(TableStage::Execution)
                && refused.reason.starts_with(SCHEMA_SAYS)
                && locus
                    .expression
                    .zip(locus.index)
                    .is_some_and(|(expression, at)| {
                        // A drop of nulls or of NaNs before the call in its expression, or in an
                        // argument of the root of the expression.
                        expression.methods()[..at].iter().any(is_a_drop)
                            || matches!(expression.root(), Root::Call(root)
                            if operands(root)
                                .into_iter()
                                .any(|(_, given)| any_call(given, &is_a_drop)))
                    })
                && refused_with_each_drop_a_fill(case, &refused.reason)
        }
        (Limit::ACastOfAValueTheDtypeCannotHold, Disagreement::PolarsRefuses(refusal)) => {
            // The rows hold the value. A table with no rows may hold it too. There, an aggregate
            // over no rows, such as the sum, is a value of its own for the cast. A literal is cast
            // at schema resolution, so the refusal is the schema's, naming the scalar. The cast is
            // the cause where Polars stops refusing for a failed cast once no cast is strict. Where
            // the schema resolves the literal, it names the call that casts it. For this reason,
            // such a refusal at a strict cast is the cast's, like one with no location.
            (has_no_location(refusal)
                && (matches!(refusal.stage, Stage::Rows | Stage::Empty)
                    || is_a_literal_that_failed_to_cast(refusal))
                || (is_a_literal_that_failed_to_cast(refusal)
                    && refusal.location.as_ref().is_some_and(|location| {
                        locate(case, location).call.is_some_and(is_a_strict_cast)
                    })))
                && is_a_failed_cast(&refusal.reason)
                && {
                    // A difference casts an unsigned integer to a signed dtype, which the other
                    // casts of the limit do not make of the failure.
                    let differences = is_an_unsigned_cast_to_a_signed_one(&refusal.reason);
                    held.iter().any(|(_, held)| {
                        any_call(held, &|call| {
                            is_a_strict_cast(call) || (differences && is_a_difference(call))
                        })
                    }) && refused_for_a_failed_cast_without_strict_casts(case, differences)
                        == Some(false)
                }
        }
        (Limit::AWindowOverAWindow, Disagreement::PolarsRefuses(refusal)) => {
            has_no_location(refusal)
                && refusal.reason.contains("aggregation context")
                && held.iter().any(|(_, held)| window_over_a_window(held))
        }
        (Limit::ADatetimeOfOneValueFilledInAnotherTimeZone, Disagreement::RuleRefuses(refused)) => {
            // The rule that `Datetime` values share a time zone refuses the fill of a shift, and
            // what the shift follows is a scalar, which Polars shifts as it does not a column.
            let locus = locate(case, &refused.location);
            matches!(refused.source, Source::Rule(rule) if rule == "moments-share-a-zone")
                && locus.call.is_some_and(|call| is(call, "Expr.shift"))
                && locus
                    .expression
                    .zip(locus.index)
                    .is_some_and(|(expression, at)| gives_a_scalar_of_literals(expression, at))
        }
        (Limit::ASubexpressionPolarsFoldsToANull, Disagreement::PolarsAllows(refused)) => {
            // The refused call is given an expression that holds a call that Polars folds, which a
            // call follows, and Polars refuses the case, with every such call left out, for the
            // tables' reason. A call that follows a fold in its own expression is asked of a value
            // of its dtype instead ([`super::probe::settle_on_a_value`]), and a panic is the panic
            // limit's.
            !is_panic(&refused.reason)
                && locate(case, &refused.location).call.is_some_and(|call| {
                    operands(call)
                        .into_iter()
                        .any(|(_, given)| holds_a_fold_before_a_method(given))
                })
                && refused_without_folds(case, refused) == Some(true)
        }
        (Limit::AGatherIndexOutOfBounds, Disagreement::PolarsRefuses(refusal)) => {
            // The rows hold the indices a gather is given, and a table with no rows has none that
            // is within them. The gather is the cause where Polars stops refusing for an index out
            // of bounds once each gather is told to give a null for one, as the tables measured it.
            (has_no_location(refusal) && matches!(refusal.stage, Stage::Rows | Stage::Empty))
                && says_an_index_is_out_of_bounds(&refusal.reason)
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_a_gather_that_may_refuse))
                && refused_for_an_index_out_of_bounds_with_gathers_that_give_nulls(case)
                    == Some(false)
        }
        (Limit::AnArrayWidthTheListsDoNotHave, Disagreement::PolarsRefuses(refusal)) => {
            has_no_location(refusal)
                && refusal.stage == Stage::Rows
                && width_named(&refusal.reason).is_some_and(|named| {
                    held.iter()
                        .any(|(_, held)| any_call(held, &|call| is_a_to_array_of(call, named)))
                        && refused_for_a_width_without_arrays(case, named) == Some(false)
                })
        }
        (Limit::ANullElementOfACount, Disagreement::PolarsAllows(refused)) => {
            matches!(refused.source, Source::Polars)
                && (refused.reason.contains("to `null` failed")
                    || refused.reason.contains("could not evaluate comparison"))
                && locate(case, &refused.location)
                    .call
                    .is_some_and(is_a_count_of_a_null)
                && the_tables_stop_refusing_a_cast_to_null_for_elements_with_dtype(case)
                    == Some(true)
                && polars_allows_the_null_with_the_elements_dtype(case) == Some(true)
        }
        (Limit::ASampleBeyondWhatItFollows, Disagreement::PolarsRefuses(refusal)) => {
            // What a sample follows is why where Polars stops refusing for a sample past it once
            // each is told to draw with replacement, as the tables measured it.
            has_no_location(refusal)
                && matches!(refusal.stage, Stage::Schema | Stage::Rows | Stage::Empty)
                && says_a_sample_is_beyond_what_it_follows(&refusal.reason)
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_a_sample_that_may_not_replace))
                && refused_for_a_sample_beyond_what_it_follows_with_samples_that_replace(case)
                    == Some(false)
        }
        (Limit::AnElementTheReceiverCannotTake, Disagreement::PolarsRefuses(refusal)) => {
            // The refusal is of the schema, which Polars resolves where it casts the element, and
            // the literal is why where Polars stops refusing once each element is a null. The
            // control cannot fail today: in Polars 2.2.0 the two messages come only from the cast
            // rule that `index_of` alone uses (`type_coercion/mod.rs`,
            // `CastingRules::FirstArgLossless`), which a null element always passes. It stays for
            // the day another function gains them.
            refusal.stage == Stage::Schema
                && says_a_literal_without_dtype_does_not_cast_losslessly(&refusal.reason)
                && held
                    .iter()
                    .any(|(_, held)| any_call(held, &is_an_index_of_given_an_element))
                && refused_for_a_literal_without_dtype_with_null_elements(case) == Some(false)
        }
        _ => false,
    }
}

/// The words of Polars for a sample larger than what it follows, without replacement.
const A_SAMPLE_BEYOND_THE_POPULATION: &str =
    "cannot take a larger sample than the total population";

/// The words of Polars for a fraction of the values of a list outside 0 to 1, without replacement.
const A_FRACTION_OUTSIDE_ZERO_TO_ONE: &str = "fraction must be between 0.0 and 1.0";

/// Whether the reason is Polars' refusal of a sample without replacement for what it follows.
fn says_a_sample_is_beyond_what_it_follows(reason: &str) -> bool {
    reason.contains(A_SAMPLE_BEYOND_THE_POPULATION)
        || reason.contains(A_FRACTION_OUTSIDE_ZERO_TO_ONE)
}

/// Whether the call is a sample that is not told to draw with replacement.
fn is_a_sample_that_may_not_replace(call: &Call) -> bool {
    matches!(call.entry_id(), "Expr.sample" | "Expr.list.sample")
        && !matches!(
            call.argument("with_replacement"),
            Some(Value::Boolean(Some(true)))
        )
}

/// The case with every sample told to draw with replacement, which the tables measured, or `None`
/// where the guard of the harness holds that case: a sample that draws more than the guard allows
/// is never asked of Polars, so it is no control.
fn case_with_samples_that_replace(case: &Case) -> Option<Case> {
    let control = case_changed(case, &|call| {
        if !is_a_sample_that_may_not_replace(call) {
            return None;
        }
        let mut given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .filter(|given| given.parameter() != "with_replacement")
            .map(|given| (given.parameter(), given.value().clone()))
            .collect();
        given.push(("with_replacement", Value::Boolean(Some(true))));
        checked_call(entry_of(call), given).ok()
    })?;
    (!super::target::sample_is_past_what_is_asked(&control)
        && !super::target::range_is_past_what_is_asked(&control)
        && !super::target::repeat_is_past_what_is_asked(&control)
        && !super::target::shape_is_past_what_is_asked(&control))
    .then_some(control)
}

/// Whether Polars refuses the case for a sample past what it follows still when each sample draws
/// with replacement: the sample is then no cause of the refusal. `None` where no sample can be told
/// to, or where the control is a case that is not asked.
fn refused_for_a_sample_beyond_what_it_follows_with_samples_that_replace(
    case: &Case,
) -> Option<bool> {
    changed(case_with_samples_that_replace(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| says_a_sample_is_beyond_what_it_follows(&refusal.reason))
        })
    })
}

/// Whether the reason is Polars' refusal of an element that is a literal without an explicit dtype,
/// which it cannot cast to the dtype of the values `index_of` follows without a loss: a float
/// literal beside a float dtype of fewer than 64 bits, an integer literal a float dtype's mantissa
/// does not hold, or an integer literal cast to a receiver that is itself a literal without an
/// explicit dtype ("cannot cast <integer> losslessly to dyn float"). The refusal of an element with
/// a dtype of its own, or of a string, says the dtypes it casts between, and is not it.
fn says_a_literal_without_dtype_does_not_cast_losslessly(reason: &str) -> bool {
    reason.starts_with("cannot cast losslessly from dyn float to ")
        || reason
            .strip_prefix("cannot cast ")
            .and_then(|rest| rest.split_once(" losslessly to "))
            .is_some_and(|(number, _)| number.parse::<f64>().is_ok())
}

/// Whether the expression is a null literal with no dtype, which every dtype takes.
fn is_a_null_literal(expression: &Expression) -> bool {
    expression.methods().is_empty()
        && matches!(expression.root(), Root::Call(root)
            if root.entry_id() == "polars.lit"
                && matches!(root.argument("value"), Some(Value::Boolean(None)))
                && root.argument("dtype").is_none())
}

/// Whether the call is an `index_of` given an element that is not a null with no dtype.
fn is_an_index_of_given_an_element(call: &Call) -> bool {
    is(call, "Expr.index_of")
        && operands(call)
            .into_iter()
            .any(|(parameter, element)| parameter == "element" && !is_a_null_literal(element))
}

/// The case with the element of each `index_of` made a null, which Polars takes beside any dtype.
fn case_with_null_elements(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is_an_index_of_given_an_element(call) {
            return None;
        }
        let mut given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .filter(|given| given.parameter() != "element")
            .map(|given| (given.parameter(), given.value().clone()))
            .collect();
        given.push(("element", Value::Expression(a_null_literal()?)));
        checked_call(entry_of(call), given).ok()
    })
}

/// Whether Polars still refuses the case for a lossy cast of an element when each element is a
/// null. The literal is then no cause. `None` where no element can be made one.
fn refused_for_a_literal_without_dtype_with_null_elements(case: &Case) -> Option<bool> {
    changed(case_with_null_elements(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                says_a_literal_without_dtype_does_not_cast_losslessly(&refusal.reason)
            })
        })
    })
}

/// Whether the call is a condition with a predicate that holds a struct: one `polars.struct` makes,
/// or a call that gives one of strings, a list, an array or a count, which a comparison or a method
/// then takes field by field, so the predicate is no Boolean.
fn is_a_condition_of_a_compared_struct(call: &Call) -> bool {
    const MAKERS: [&str; 8] = [
        "polars.struct",
        "Expr.value_counts",
        "Expr.rle",
        "Expr.list.to_struct",
        "Expr.arr.to_struct",
        "Expr.str.split_exact",
        "Expr.str.splitn",
        "Expr.str.extract_groups",
    ];
    (is(call, "polars.when") || is(call, "Then.when"))
        && operands(call).into_iter().any(|(parameter, predicate)| {
            parameter == "predicates"
                && any_call(predicate, &|inside| {
                    MAKERS.iter().any(|maker| is(inside, maker))
                })
        })
}

/// The case with the predicates of each condition made a `true` literal, which a branch is run for.
fn case_with_true_predicates(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !(is(call, "polars.when") || is(call, "Then.when")) {
            return None;
        }
        let truth = checked_expression(
            Root::Call(
                checked_call(
                    dageist_catalog::entry("polars.lit")?,
                    vec![("value", Value::Boolean(Some(true)))],
                )
                .ok()?,
            ),
            Vec::new(),
        )
        .ok()?;
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                if given.parameter() == "predicates" {
                    (
                        given.parameter(),
                        Value::List(vec![Value::Expression(truth.clone())]),
                    )
                } else {
                    (given.parameter(), given.value().clone())
                }
            })
            .collect();
        checked_call(dageist_catalog::entry(call.entry_id())?, given).ok()
    })
}

/// Whether Polars refuses the case, with each predicate a `true` literal, for the reason the tables
/// gave: the predicate is then why it allows the case. `None` where no condition is there.
fn refused_when_the_predicates_are_true(case: &Case, refused: &Refused) -> Option<bool> {
    changed(case_with_true_predicates(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                same_reason(&refused.source, &refused.reason, &refusal.reason)
                    || is_refused_for_the_same_supertype(&refused.reason, &refusal.reason)
            })
        })
    })
}

/// The case with its join made a left join, which runs the keys of the left table where an inner
/// join with only null keys on the other side does not. `None` where the join is no inner join.
fn case_with_a_left_join(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is(call, "LazyFrame.join")
            || call
                .argument("how")
                .is_some_and(|how| !matches!(how, Value::Choice(word) if word == "inner"))
        {
            return None;
        }
        let mut given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .filter(|given| given.parameter() != "how")
            .map(|given| (given.parameter(), given.value().clone()))
            .collect();
        given.push(("how", Value::Choice("left".to_owned())));
        checked_call(dageist_catalog::entry("LazyFrame.join")?, given).ok()
    })
}

/// Whether two refusals say the same of a call and differ in the dtype that they name of what it
/// was given. The tables measured that on the sample's column, and the control runs on the case's
/// own. Two such refusals have the same words before that dtype.
fn is_refused_for_the_same_supertype(tables: &str, control: &str) -> bool {
    const MARKERS: [&str; 2] = [", got ", " for dtype "];
    let objection = |reason: &str| {
        MARKERS
            .iter()
            .filter_map(|marker| reason.find(marker))
            .min()
            .map(|at| reason[..at].to_owned())
    };
    objection(tables).is_some() && objection(tables) == objection(control)
}

/// Whether Polars refuses the case, run as a left join, for the reason the tables gave of its
/// keys: the join is then why it allows the case. `None` where the join is no inner join.
fn refused_when_the_join_keeps_the_left_rows(case: &Case, refused: &Refused) -> Option<bool> {
    changed(case_with_a_left_join(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|refusal| {
                same_reason(&refused.source, &refused.reason, &refusal.reason)
                    || is_refused_for_the_same_supertype(&refused.reason, &refusal.reason)
            })
        })
    })
}

/// Whether the expression holds the JSON of a struct, whose methods up to it make what it writes.
fn holds_a_json(expression: &Expression) -> bool {
    expression
        .methods()
        .iter()
        .any(|method| is(method, "Expr.struct.json_encode"))
}

/// How many methods make the JSON of an expression that holds one: up to and with its
/// `json_encode`.
fn methods_that_write_a_json(expression: &Expression) -> usize {
    expression
        .methods()
        .iter()
        .position(|method| is(method, "Expr.struct.json_encode"))
        .map_or(0, |at| at + 1)
}

/// The case with the expression that writes a JSON made a string of a scalar that is not numeric.
/// The methods after the JSON read that string as they read the JSON.
fn case_with_a_string_for_the_json(case: &Case) -> Option<Case> {
    let step = &case.document.steps()[0];
    let rebuilt = Step::new(
        step.id().clone(),
        call_with_columns_cut_for(
            step.call(),
            &holds_a_json,
            &|_| "1d".to_owned(),
            &|_| None,
            &|_| false,
            &methods_that_write_a_json,
            true,
        )?,
    )
    .ok()?;
    Some(Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document: Document::new(vec![rebuilt]).ok()?,
    })
}

/// Whether Polars refuses the case for a failed parse of a string still when a non-numeric string
/// stands where the JSON is. The JSON is then why it allows the case, as its string is numeric.
/// `None` where no expression holds a JSON.
fn refused_for_a_cast_of_a_string_without_the_json(case: &Case) -> Option<bool> {
    changed(case_with_a_string_for_the_json(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| refusal.reason.starts_with("conversion from `str` to"))
        })
    })
}

/// What Polars refuses a gather, and a list's or an array's `get`, with when an index is beyond
/// what it follows.
const INDICES_OUT_OF_BOUNDS: [&str; 2] = [
    "gather indices are out of bounds",
    "get index is out of bounds",
];

/// Whether the reason is Polars' for an index beyond what a gather or a `get` follows.
fn says_an_index_is_out_of_bounds(reason: &str) -> bool {
    INDICES_OUT_OF_BOUNDS
        .iter()
        .any(|words| reason.contains(words))
}

/// Whether the call is a gather, or a `get` of an expression, a list or an array, that is not told
/// to give a null for an index out of bounds.
fn is_a_gather_that_may_refuse(call: &Call) -> bool {
    matches!(
        call.entry_id(),
        "Expr.gather" | "Expr.get" | "Expr.list.get" | "Expr.arr.get"
    ) && !matches!(
        call.argument("null_on_oob"),
        Some(Value::Boolean(Some(true)))
    )
}

/// The case with each gather, and each `get`, told to give a null for an index out of bounds, as
/// the tables measured it.
fn case_with_gathers_that_give_nulls(case: &Case) -> Option<Case> {
    case_changed(case, &|call| {
        if !is_a_gather_that_may_refuse(call) {
            return None;
        }
        let mut given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .filter(|given| given.parameter() != "null_on_oob")
            .map(|given| (given.parameter(), given.value().clone()))
            .collect();
        given.push(("null_on_oob", Value::Boolean(Some(true))));
        checked_call(entry_of(call), given).ok()
    })
}

/// Whether Polars refuses the case for an index out of bounds still when each gather gives a null
/// for one: the gather is then no cause of the refusal. `None` where no gather can be told to.
fn refused_for_an_index_out_of_bounds_with_gathers_that_give_nulls(case: &Case) -> Option<bool> {
    changed(case_with_gathers_that_give_nulls(case), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| says_an_index_is_out_of_bounds(&refusal.reason))
        })
    })
}

/// What Polars refuses `to_array` with when a list is not of the width.
const A_WIDTH_NOT_ALL_HAVE: &str = "not all elements have the specified width ";

/// The width a refusal says not all elements have.
fn width_named(reason: &str) -> Option<i64> {
    reason
        .strip_prefix(A_WIDTH_NOT_ALL_HAVE)?
        .split(|character: char| !character.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// Whether `call` is a `to_array` of the width `named`.
fn is_a_to_array_of(call: &Call, named: i64) -> bool {
    is(call, "Expr.list.to_array")
        && matches!(call.argument("width"), Some(Value::Integer(width)) if *width == named)
}

/// The case with each `to_array` of the width `named` made a `head` of that many values. A `head`
/// keeps each sub-list as it is where it is not longer.
fn case_with_heads_for_arrays(case: &Case, named: i64) -> Option<Case> {
    case_changed(case, &|call| {
        if !is_a_to_array_of(call, named) {
            return None;
        }
        let count = checked_expression(
            Root::Call(
                checked_call(
                    dageist_catalog::entry("polars.lit")?,
                    vec![("value", Value::Integer(named))],
                )
                .ok()?,
            ),
            Vec::new(),
        )
        .ok()?;
        checked_call(
            dageist_catalog::entry("Expr.list.head")?,
            vec![("n", Value::Expression(count))],
        )
        .ok()
    })
}

/// Whether Polars refuses the case for a width that not all elements have still when no `to_array`
/// of that width makes an array: the width is then no cause. `None` where none does.
fn refused_for_a_width_without_arrays(case: &Case, named: i64) -> Option<bool> {
    changed(case_with_heads_for_arrays(case, named), case).map(|control| {
        (0..RUNS).any(|_| {
            observe(&control)
                .refusal
                .is_some_and(|refusal| width_named(&refusal.reason).is_some())
        })
    })
}

/// Whether `call` is a `count_matches` of a list or an array given the null literal as its
/// element.
fn is_a_count_of_a_null(call: &Call) -> bool {
    matches!(
        call.entry_id(),
        "Expr.list.count_matches" | "Expr.arr.count_matches"
    ) && matches!(call.argument("element"), Some(Value::Expression(element))
        if is_the_null_literal_without_dtype(element))
}

/// The case with each null given as the element of a count of matches a null of the dtype of the
/// values the list holds, which the tables measure as that dtype and not as an integer.
fn case_with_null_elements_with_dtype(case: &Case) -> Option<Case> {
    let dtype = case.receiver.element()?.class().example_dtype();
    let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).ok()?;
    case_changed(case, &|call| {
        if !is_a_count_of_a_null(call) {
            return None;
        }
        let null = checked_call(
            dageist_catalog::entry("polars.lit")?,
            vec![
                ("value", Value::Boolean(None)),
                ("dtype", Value::Dtype(dtype.clone())),
            ],
        )
        .ok()?;
        let element = checked_expression(Root::Call(null), Vec::new()).ok()?;
        let given: Vec<(&str, Value)> = call
            .arguments()
            .iter()
            .map(|given| {
                let value = if given.parameter() == "element" {
                    Value::Expression(element.clone())
                } else {
                    given.value().clone()
                };
                (given.parameter(), value)
            })
            .collect();
        checked_call(entry_of(call), given).ok()
    })
}

/// Whether the tables stop refusing a cast to Null, or a comparison with the null's dtype,
/// once each null element is given the dtype of the values the list holds. `None` where none is.
fn the_tables_stop_refusing_a_cast_to_null_for_elements_with_dtype(case: &Case) -> Option<bool> {
    changed(case_with_null_elements_with_dtype(case), case).map(|control| {
        !matches!(
            predict(&control).verdict,
            Verdict::Refuses(refused)
                if refused.reason.contains("to `null` failed")
                    || refused.reason.contains("could not evaluate comparison")
        )
    })
}

/// Whether Polars still allows the case once each null element of a count of matches is given the
/// dtype of the values the list holds: the null is then no cause of what it says, and the tables'
/// refusal is. `None` where no null is given that dtype.
fn polars_allows_the_null_with_the_elements_dtype(case: &Case) -> Option<bool> {
    changed(case_with_null_elements_with_dtype(case), case)
        .map(|control| (0..RUNS).all(|_| observe(&control).refusal.is_none()))
}

/// The limits that excuse the disagreement of `prediction` and `observed` for `case`, in the order
/// of [`Limit::ALL`]. No limit when the case does not disagree, or no limit is why it does.
pub fn excuses(case: &Case, prediction: &Prediction, observed: &Observed) -> Vec<Limit> {
    // `DAGEIST_FUZZ_STRICT=1` holds the tables to everything, to see what the limits excuse.
    if strict() {
        return Vec::new();
    }
    let disagreement = match (&prediction.verdict, &observed.refusal) {
        (Verdict::Allows, Some(refusal)) => Disagreement::PolarsRefuses(refusal),
        (Verdict::Refuses(refused), None) if matches!(refused.source, Source::Polars) => {
            Disagreement::PolarsAllows(refused)
        }
        (Verdict::Refuses(refused), None) if matches!(refused.source, Source::Rule(_)) => {
            Disagreement::RuleRefuses(refused)
        }
        _ => return Vec::new(),
    };
    let own: Vec<Limit> = Limit::ALL
        .into_iter()
        .filter(|limit| applies(*limit, case, &disagreement, prediction, observed))
        .collect();
    if own.is_empty() {
        excuses_as_in_a_select(case, &disagreement)
    } else {
        own
    }
}

/// The limits that excuse a case of a step that groups, where the expression it disagrees at is
/// excused by them in a plain `select`. The limits are about what an expression is given, as a
/// literal of a dtype the step engine casts strictly or a replacement that lists a null, which is
/// the same in the calls after `group_by` as in a `select`; the case that is asked is the
/// expression alone in a `select`, which must disagree the same way for a limit to excuse it, so a
/// disagreement that only the group makes is none of theirs.
fn excuses_as_in_a_select(case: &Case, disagreement: &Disagreement) -> Vec<Limit> {
    if case.document.steps()[0].methods().is_empty() {
        return Vec::new();
    }
    let location = match disagreement {
        Disagreement::PolarsRefuses(refusal) => refusal.location.as_ref(),
        Disagreement::PolarsAllows(refused) => Some(&refused.location),
        Disagreement::RuleRefuses(_) => return Vec::new(),
    };
    let Some(selected) = as_a_select(case, location) else {
        return Vec::new();
    };
    let predicted = predict(&selected);
    let observed = observe_checked(&selected);
    // The same way is the same stage and the same objection: a refusal that only the group makes
    // is not hidden by another that the expression makes alone.
    let the_same_way = match (&predicted.verdict, &observed.refusal, disagreement) {
        (Verdict::Allows, Some(alone), Disagreement::PolarsRefuses(here)) => is_the_same_objection(
            Some(&alone.stage),
            &alone.reason,
            Some(&here.stage),
            &here.reason,
        ),
        (Verdict::Refuses(alone), None, Disagreement::PolarsAllows(here)) => {
            matches!(alone.source, Source::Polars)
                && is_the_same_objection(
                    alone.stage.as_ref(),
                    &alone.reason,
                    here.stage.as_ref(),
                    &here.reason,
                )
        }
        _ => false,
    };
    if the_same_way {
        excuses(&selected, &predicted, &observed)
    } else {
        Vec::new()
    }
}

/// Whether a key of a step that groups drops the nulls or the NaNs it reads, at any depth.
pub fn a_key_drops_values(case: &Case) -> bool {
    let step = &case.document.steps()[0];
    step.call()
        .arguments()
        .iter()
        .filter(|given| matches!(given.parameter(), "by" | "named_by"))
        .flat_map(|given| match given.value() {
            Value::List(items) => items.iter().collect::<Vec<_>>(),
            Value::Pairs(pairs) => pairs.iter().map(|(_, entry)| entry).collect(),
            other => vec![other],
        })
        .any(|key| matches!(key, Value::Expression(key) if any_call(key, &is_a_drop)))
}

/// Whether the predicate of a `having` at `location` is null in every group of the sample: the
/// step's group by is run with that predicate, tested for being no null, as its only aggregate.
fn is_null_in_every_group(case: &Case, location: &Location) -> bool {
    let step = &case.document.steps()[0];
    let Some(predicate) = expression_at(step, location) else {
        return false;
    };
    let Some(not_null) = dageist_catalog::entry("Expr.is_not_null")
        .and_then(|entry| checked_call(entry, Vec::new()).ok())
    else {
        return false;
    };
    let methods: Vec<Call> = predicate
        .methods()
        .iter()
        .cloned()
        .chain(std::iter::once(not_null))
        .collect();
    let control = checked_expression(predicate.root().clone(), methods)
        .ok()
        .and_then(|tested| {
            let agg = checked_call(
                dageist_catalog::entry("LazyGroupBy.agg")?,
                vec![("aggs", Value::List(vec![Value::Expression(tested)]))],
            )
            .ok()?;
            let step =
                Step::with_methods(step.id().clone(), step.call().clone(), vec![agg]).ok()?;
            Document::new(vec![step]).ok()
        });
    let Some(control) = control else {
        return false;
    };
    let frames = Frames::with_key(case.receiver, case.argument, &case.structs, None);
    asked::first_rows(&control, &frames).is_some_and(|rows| {
        rows.height() > 0
            && rows.width() > 0
            && rows
                .columns()
                .last()
                .and_then(|column| {
                    column
                        .bool()
                        .ok()
                        .map(|booleans| booleans.iter().all(|boolean| boolean == Some(false)))
                })
                .unwrap_or(false)
    })
}

/// Whether two refusals of Polars are one objection: the same stage and the same reason, as the
/// probes read a reason.
pub fn is_the_same_objection<S: PartialEq>(
    stage: Option<&S>,
    reason: &str,
    other_stage: Option<&S>,
    other_reason: &str,
) -> bool {
    stage == other_stage && same_reason(&Source::Polars, reason, other_reason)
}

/// The keys of a step that groups, as the items of a `select` of the same frames.
pub fn keys_as_a_select(case: &Case) -> Option<Case> {
    let step = &case.document.steps()[0];
    let keys: Vec<Value> = step
        .call()
        .arguments()
        .iter()
        .filter(|given| matches!(given.parameter(), "by" | "named_by"))
        .flat_map(|given| match given.value() {
            Value::List(items) => items.clone(),
            Value::Pairs(pairs) => pairs.iter().map(|(_, entry)| entry.clone()).collect(),
            other => vec![other.clone()],
        })
        .filter(|key| matches!(key, Value::Expression(_)))
        .collect();
    if keys.is_empty() {
        return None;
    }
    let select = checked_call(
        dageist_catalog::entry("LazyFrame.select")?,
        vec![("exprs", Value::List(keys))],
    )
    .ok()?;
    Some(Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document: Document::new(vec![Step::new(step.id().clone(), select).ok()?]).ok()?,
    })
}

/// The expression of a step that groups that `location` is in, alone in a `select` of the same
/// frames, or every expression the step holds where the location does not name one, as a refusal of
/// the rows does not.
pub fn as_a_select(case: &Case, location: Option<&Location>) -> Option<Case> {
    let step = &case.document.steps()[0];
    let expressions = location
        .and_then(|location| expression_at(step, location))
        .map_or_else(|| expressions_of(step), |expression| vec![expression]);
    if expressions.is_empty() {
        return None;
    }
    let select = checked_call(
        dageist_catalog::entry("LazyFrame.select")?,
        vec![(
            "exprs",
            Value::List(expressions.into_iter().map(Value::Expression).collect()),
        )],
    )
    .ok()?;
    let step = Step::new(step.id().clone(), select).ok()?;
    Some(Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document: Document::new(vec![step]).ok()?,
    })
}

/// Whether `location` is in a call after the group by of a step that groups, which evaluates its
/// expressions on the values of each group: the aggregates of `agg` and the predicates of `having`.
/// The keys of the group by are in the call itself, and are evaluated as the items of a select are.
fn is_in_a_call_after_the_group_by(location: &Location) -> bool {
    matches!(location.path().first(), Some(Segment::Method(_)))
}

/// The aggregates and the predicates of a step that groups, as the items of a `select` of the same
/// frames, the named ones named as they are. `None` where the step holds none: a count and a
/// shortcut aggregate the columns that are not keys, and no expression is asked.
fn aggregates_as_a_select(case: &Case) -> Option<Case> {
    let step = &case.document.steps()[0];
    let mut items: Vec<Value> = Vec::new();
    let mut named: Vec<(Value, Value)> = Vec::new();
    for method in step.methods() {
        for given in method.arguments() {
            match (given.parameter(), given.value()) {
                ("aggs" | "predicates", Value::List(values)) => items.extend(
                    values
                        .iter()
                        .filter(|value| matches!(value, Value::Expression(_)))
                        .cloned(),
                ),
                ("named_aggs", Value::Pairs(pairs)) => named.extend(pairs.iter().cloned()),
                _ => {}
            }
        }
    }
    let mut arguments = Vec::new();
    if !items.is_empty() {
        arguments.push(("exprs", Value::List(items)));
    }
    if !named.is_empty() {
        arguments.push(("named_exprs", Value::Pairs(named)));
    }
    if arguments.is_empty() {
        return None;
    }
    let select = checked_call(dageist_catalog::entry("LazyFrame.select")?, arguments).ok()?;
    Some(Case {
        receiver: case.receiver,
        argument: case.argument,
        structs: case.structs.clone(),
        document: Document::new(vec![Step::new(step.id().clone(), select).ok()?]).ok()?,
    })
}

/// Whether Polars, asked of the expression that `refused` is at alone as the item of a `select` of
/// the same frames, refuses it for what the tables say of it, which it allows as the aggregate or
/// the predicate of a group: the tables are right of what a select does, and the group is why the
/// refusal does not stand. Where the tables say the schema gives one dtype and the rows another,
/// that is the target's own comparison, which a select shows as it does a refusal of Polars's.
fn refused_alone_in_a_select(case: &Case, refused: &Refused) -> bool {
    as_a_select(case, Some(&refused.location)).is_some_and(|control| {
        (0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|alone| {
                if is_the_targets_own(&refused.reason) {
                    alone.reason == refused.reason
                } else {
                    same_reason(&Source::Polars, &refused.reason, &alone.reason)
                }
            })
        })
    })
}

/// Whether Polars refuses a step that groups for `refusal`, where it does not refuse its
/// aggregates and predicates for that objection as the items of a `select` of the same frames: the
/// kernels that take the values of each group are then the cause.
fn refused_by_the_group_alone(case: &Case, refusal: &Refusal) -> bool {
    aggregates_as_a_select(case).is_some_and(|control| {
        !(0..RUNS).any(|_| {
            observe(&control).refusal.is_some_and(|alone| {
                is_the_same_objection(
                    Some(&alone.stage),
                    &alone.reason,
                    Some(&refusal.stage),
                    &refusal.reason,
                )
            })
        })
    })
}

/// The expression of the step's own call or of a call after it that `location` is in.
fn expression_at(step: &Step, location: &Location) -> Option<Expression> {
    let mut path = location.path().iter();
    let call = match location.path().first()? {
        Segment::Method(at) => {
            path.next();
            step.methods().get(*at)?
        }
        _ => step.call(),
    };
    let Some(Segment::Parameter(parameter)) = path.next() else {
        return None;
    };
    match (call.argument(parameter)?, path.next()) {
        (Value::List(items), Some(Segment::Item(at))) => match items.get(*at)? {
            Value::Expression(expression) => Some(expression.clone()),
            _ => None,
        },
        (Value::Expression(expression), _) => Some(expression.clone()),
        _ => None,
    }
}

/// Every expression the arguments of the step's calls hold.
fn expressions_of(step: &Step) -> Vec<Expression> {
    std::iter::once(step.call())
        .chain(step.methods())
        .flat_map(Call::arguments)
        .flat_map(|argument| match argument.value() {
            Value::List(items) => items.iter().collect::<Vec<_>>(),
            value => vec![value],
        })
        .filter_map(|value| match value {
            Value::Expression(expression) => Some(expression.clone()),
            _ => None,
        })
        .collect()
}

/// The limits that excuse a prefix of an expression that Polars refuses, with `reason`, where the
/// tables allow it and say nothing of the case as a whole: the refusal is of the prefix and of no
/// location, as the runner that asks about it in a plain `select` finds it.
pub fn excuses_a_refused_prefix(
    case: &Case,
    prediction: &Prediction,
    observed: &Observed,
    reason: &str,
) -> Vec<Limit> {
    if strict() {
        return Vec::new();
    }
    let refusal = Refusal {
        stage: Stage::Schema,
        at: String::new(),
        location: None,
        reason: reason.to_owned(),
    };
    Limit::ALL
        .into_iter()
        .filter(|limit| {
            applies(
                *limit,
                case,
                &Disagreement::PolarsRefuses(&refusal),
                prediction,
                observed,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! A limit excuses a disagreement only where it is the cause: the same feature somewhere else
    //! in the case excuses nothing. Each limit is tested so, or, where Polars' refusal has no
    //! location (the rows, a panic), by the reason that gates it.

    use dageist_catalog::allowed::Representative;
    use dageist_editor::document::{Document, Step};
    use dageist_engine_contract::DocumentDtype;
    use dageist_engine_contract::StepId;
    use dageist_polars::polars_types::from_polars_dtype;

    use super::super::predict::Traced;
    use super::*;

    // ----- Building cases and disagreements

    fn call(id: &str, given: Vec<(&str, Value)>) -> Call {
        checked_call(dageist_catalog::entry(id).expect("an entry"), given).expect("a call")
    }

    fn column(name: &str) -> Call {
        call(
            "polars.col",
            vec![("name", Value::Columns(vec![name.to_owned()]))],
        )
    }

    /// The integer 1 as a literal of `Int8`.
    fn literal() -> Call {
        let dtype = DocumentDtype::new(
            Representative::Int8.example_dtype(),
            TimeZonePolicy::Validate,
        )
        .expect("a dtype");
        call(
            "polars.lit",
            vec![("value", Value::Integer(1)), ("dtype", Value::Dtype(dtype))],
        )
    }

    fn null() -> Call {
        call("polars.lit", vec![("value", Value::Boolean(None))])
    }

    fn expression_from(root: Call, methods: &[&str]) -> Expression {
        expression_of(
            root,
            methods.iter().map(|id| call(id, Vec::new())).collect(),
        )
    }

    fn expression_of(root: Call, methods: Vec<Call>) -> Expression {
        checked_expression(Root::Call(root), methods).expect("a chain")
    }

    fn many(items: Vec<Expression>) -> Value {
        Value::List(items.into_iter().map(Value::Expression).collect())
    }

    fn compared_with(id: &str, other: Expression) -> Call {
        call(id, vec![("other", Value::Expression(other))])
    }

    fn over(key: &str, mapping: Option<&str>) -> Call {
        let mut given = vec![(
            "partition_by",
            many(vec![expression_from(column(key), &[])]),
        )];
        if let Some(word) = mapping {
            given.push(("mapping_strategy", Value::Choice(word.to_owned())));
        }
        call("Expr.over", given)
    }

    fn case_of(step: Call) -> Case {
        let step = Step::new(StepId::new("s").expect("an identifier"), step).expect("a step");
        Case {
            receiver: Representative::Int64,
            argument: Representative::Int64,
            structs: Structs::default(),
            document: Document::new(vec![step]).expect("a document"),
        }
    }

    fn select(items: Vec<Expression>) -> Case {
        case_of(call("LazyFrame.select", vec![("exprs", many(items))]))
    }
    fn join(left: Expression, right: Expression) -> Case {
        case_of(call(
            "LazyFrame.join",
            vec![
                ("other", Value::Table("other".to_owned())),
                ("left_on", many(vec![left])),
                ("right_on", many(vec![right])),
            ],
        ))
    }

    fn pivot(aggregate: Expression) -> Case {
        case_of(call(
            "LazyFrame.pivot",
            vec![
                ("on", Value::Columns(vec!["h".to_owned()])),
                ("on_columns", Value::Table("on_h".to_owned())),
                ("values", Value::Columns(vec!["a".to_owned()])),
                ("aggregate_function", Value::Expression(aggregate)),
            ],
        ))
    }

    fn step_location() -> Location {
        Location::of_step(0, Some(StepId::new("s").expect("an identifier")))
    }

    fn at(path: &[Segment]) -> Location {
        path.iter().cloned().fold(step_location(), Location::then)
    }

    fn parameter(name: &str) -> Segment {
        Segment::Parameter(name.to_owned())
    }

    /// The location of the method at index `method` of item `item` of the parameter `name`.
    fn method_location_of(name: &str, item: usize, method: usize) -> Location {
        at(&[
            parameter(name),
            Segment::Item(item),
            Segment::Method(method),
        ])
    }

    fn prediction(verdict: Verdict, expressions: Vec<Traced>) -> Prediction {
        Prediction {
            verdict,
            expressions,
        }
    }

    /// The tables refuse the case at `location`, at `stage`, and Polars allows it.
    fn tables_refuse(
        case: &Case,
        location: Location,
        stage: Option<TableStage>,
        reason: &str,
    ) -> Vec<Limit> {
        let verdict = Verdict::Refuses(Refused {
            source: Source::Polars,
            at: location.to_string(),
            location,
            stage,
            reason: reason.to_owned(),
            argument_unknown: false,
        });
        excuses(case, &prediction(verdict, Vec::new()), &Observed::default())
    }

    /// A named rule refuses the case at `location`, and Polars allows it.
    fn rule_refuses(
        case: &Case,
        location: Location,
        rule: &'static str,
        reason: &str,
    ) -> Vec<Limit> {
        let verdict = Verdict::Refuses(Refused {
            source: Source::Rule(rule),
            at: location.to_string(),
            location,
            stage: None,
            reason: reason.to_owned(),
            argument_unknown: false,
        });
        excuses(case, &prediction(verdict, Vec::new()), &Observed::default())
    }

    /// The tables allow the case and Polars refuses it, at `location` if it said.
    fn polars_refuses(
        case: &Case,
        location: Option<Location>,
        stage: Stage,
        reason: &str,
        traced: Vec<Traced>,
    ) -> Vec<Limit> {
        let observed = Observed {
            refusal: Some(Refusal {
                stage,
                at: String::new(),
                location,
                reason: reason.to_owned(),
            }),
            expressions: Vec::new(),
            ..Observed::default()
        };
        excuses(case, &prediction(Verdict::Allows, traced), &observed)
    }

    /// The tables allow the case, as they do, so the prediction is theirs and not made up, and
    /// Polars refuses it at `location`, if it said.
    fn polars_refuses_what_the_tables_allow(
        case: &Case,
        location: Option<Location>,
        stage: Stage,
        reason: &str,
    ) -> Vec<Limit> {
        let prediction = predict(case);
        assert_eq!(prediction.verdict, Verdict::Allows, "the tables allow it");
        let observed = Observed {
            refusal: Some(Refusal {
                stage,
                at: String::new(),
                location,
                reason: reason.to_owned(),
            }),
            expressions: Vec::new(),
            ..Observed::default()
        };
        excuses(case, &prediction, &observed)
    }

    const ROWS: Option<TableStage> = Some(TableStage::Execution);

    // ----- Literal, aggregate

    #[test]
    fn a_literal_in_another_expression_excuses_nothing() {
        let refused = expression_from(column("a"), &["Expr.cum_sum"]);
        let elsewhere = expression_from(literal(), &["Expr.first"]);
        let case = select(vec![refused, elsewhere]);
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 0), ROWS, "no"),
            vec![]
        );
    }

    #[test]
    fn a_literal_given_to_a_later_call_of_the_expression_excuses_nothing_before_it() {
        let refused = expression_of(
            column("a"),
            vec![
                call("Expr.cum_sum", Vec::new()),
                compared_with("Expr.eq", expression_from(literal(), &[])),
            ],
        );
        let case = select(vec![refused]);
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 0), ROWS, "no"),
            vec![]
        );
    }

    /// The limits that excuse the case a kept file holds, as the target finds them: with the
    /// tables' verdict and what Polars does, which no limit's own tests make up.
    fn kept_case(name: &str) -> Case {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/allowed_fuzz/regressions")
            .join(name);
        Case::decode(&std::fs::read(path).expect("a kept case")).expect("a case")
    }

    fn excused_by_kept(name: &str) -> Vec<Limit> {
        excused_by(&kept_case(name))
    }

    fn excused_by(case: &Case) -> Vec<Limit> {
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(scope, || {
                    excuses(case, &super::super::predict::predict(case), &observe(case))
                })
                .expect("a thread")
                .join()
                .expect("the limits are asked")
        })
    }

    #[test]
    fn what_a_select_excuses_of_an_expression_is_excused_of_it_in_a_step_that_groups() {
        // A string literal that does not cast to the dtype it is given as a key: Polars refuses it
        // as it does alone in a select, where the limit excuses it.
        assert_eq!(
            excused_by_kept("uncovered-a-literal-that-does-not-cast--in-a-group-key.case"),
            vec![Limit::ALiteralThatDoesNotCast]
        );
    }

    #[test]
    fn two_refusals_are_one_objection_only_at_one_stage_for_one_reason() {
        assert!(is_the_same_objection(
            Some(&Stage::Rows),
            "incomplete mapping specified for `replace_strict`",
            Some(&Stage::Rows),
            "incomplete mapping specified for `replace_strict`",
        ));
        assert!(!is_the_same_objection(
            Some(&Stage::Rows),
            "incomplete mapping specified for `replace_strict`",
            Some(&Stage::Schema),
            "incomplete mapping specified for `replace_strict`",
        ));
        assert!(!is_the_same_objection(
            Some(&Stage::Rows),
            "incomplete mapping specified for `replace_strict`",
            Some(&Stage::Rows),
            "not yet implemented: `replace` with a replacement pattern per row",
        ));
    }

    #[test]
    fn what_is_excused_of_a_group_by_is_what_polars_does_with_the_values_of_a_group() {
        for name in [
            "uncovered-a-group-aggregate--is_close-of-a-column-of-nulls.case",
            "uncovered-a-group-aggregate--the-schema-says-null-of-a-null-literal.case",
            "uncovered-a-group-aggregate--degrees-in-the-order-of-a-window.case",
            "uncovered-a-group-aggregate--a-literal-of-text-in-a-bitwise-call.case",
            "uncovered-a-group-aggregate--a-replacement-value-of-the-length-of-a-group.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::AGroupAggregate],
                "{name}"
            );
        }
    }

    #[test]
    fn a_strict_replacement_in_a_group_by_is_excused_for_the_want_of_a_default_only() {
        // Given no default it finds the mapping incomplete, which a default lets pass.
        for name in [
            "uncovered-a-strict-replacement-given-no-default--in-a-group.case",
            "uncovered-a-strict-replacement-given-no-default--of-the-values-of-a-group.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::AStrictReplacementGivenNoDefault],
                "{name}"
            );
        }
        // Given one, the refusal is not for the want of one, and the kernels of a group are not why
        // Polars finds a mapping incomplete: no words of the reason are a cause.
        let bytes = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
                "tests/allowed_fuzz/regressions/uncovered-a-strict-replacement-given-no-default--in-a-group.case",
            ),
        )
        .expect("a kept case");
        let text = String::from_utf8(bytes).expect("text");
        let listed = r#""new":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1},"dtype":{"dtype":"Int64"}}},"methods":[]}}"#;
        let given = text.replace(
            listed,
            &format!(
                r#"{listed},"default":{{"expression":{{"root":{{"entry":"polars.lit","arguments":{{"value":{{"integer":2}},"dtype":{{"dtype":"Int64"}}}}}},"methods":[]}}}}"#
            ),
        );
        assert_ne!(given, text, "a default was added");
        let case = Case::decode(given.as_bytes()).expect("a case");
        assert_eq!(
            refused_for_a_bound(
                &case,
                None,
                Stage::Rows,
                "incomplete mapping specified for `replace_strict`"
            ),
            vec![]
        );
    }

    #[test]
    fn what_the_tables_refuse_in_a_group_is_excused_for_the_group_only_where_a_select_refuses_it() {
        // A null literal that the tables measured as a column, and a subexpression that Polars does
        // not evaluate, are excused by the limit for a literal and by a probe, not by the
        // kernels of a group: a select of the same expression does not refuse them for what
        // the tables say.
        for name in [
            "uncovered-a-literal--null-literals-replaced-in-a-group.case",
            "uncovered-a-literal--a-null-literal-compared-in-a-group.case",
            "uncovered-a-literal--a-null-literal-compared-in-a-having.case",
        ] {
            assert_eq!(excused_by_kept(name), vec![Limit::ALiteral], "{name}");
        }
        for name in [
            "stricter-a-sort-key-of-text-multiplied-in-a-group.case",
            "stricter-a-condition-of-one-expression-in-a-group.case",
        ] {
            assert!(
                !excused_by_kept(name).contains(&Limit::AGroupAggregate),
                "{name}"
            );
        }
    }

    #[test]
    fn a_having_predicate_that_is_null_in_every_group_is_cast_and_one_that_is_not_is_refused() {
        for name in [
            "uncovered-a-having-predicate-of-nulls--a-condition-of-a-comparison-of-nulls.case",
            "uncovered-a-having-predicate-of-nulls--a-condition-of-nulls-beside-a-test.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::AHavingPredicateOfNulls],
                "{name}"
            );
        }
        // The first value of a date is no null, so a having is not given a date as a null.
        let dates = Case::decode(
            br#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.group_by","arguments":{}},"methods":[{"entry":"LazyGroupBy.having","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[{"entry":"Expr.first","arguments":{}}]}}]}}},{"entry":"LazyGroupBy.agg","arguments":{}}]}]}"#,
        )
        .expect("a case");
        assert!(!excused_by(&dates).contains(&Limit::AHavingPredicateOfNulls));
    }

    #[test]
    fn a_share_outside_zero_to_one_is_excused_for_a_quantile_and_for_no_other_reason() {
        assert_eq!(
            excused_by_kept("uncovered-a-share-outside-zero-to-one.case"),
            vec![Limit::AShareOutsideZeroToOne]
        );
    }

    #[test]
    fn what_only_a_group_makes_is_not_excused_by_what_a_select_excuses() {
        // A key that drops the nulls it reads, where the order of the groups is kept, is refused
        // by Polars for lengths that differ, which the same key alone in a select is not.
        let case = Case::decode(
            br#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.group_by","arguments":{"by":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[{"entry":"Expr.drop_nulls","arguments":{}}]}}]},"maintain_order":{"boolean":true}}},"methods":[{"entry":"LazyGroupBy.agg","arguments":{}}]}]}"#,
        )
        .expect("a case");
        assert_eq!(excused_by(&case), Vec::<Limit>::new());
    }

    #[test]
    fn a_literal_is_excused_where_polars_allows_it_and_refuses_a_column_of_its_dtype() {
        // Some kept cases hold a literal given to a comparison. Others hold a literal that is the
        // root of an expression or of the other table's key. One more holds a call that follows a
        // literal and is given what the tables refuse at execution.
        for name in [
            "uncovered-a-literal--given-to-a-comparison.case",
            "uncovered-a-literal--starting-a-chain.case",
            "uncovered-a-literal--given-to-a-call-that-follows-a-literal.case",
            "uncovered-a-literal.case",
        ] {
            assert_eq!(excused_by_kept(name), vec![Limit::ALiteral], "{name}");
        }
    }

    #[test]
    fn a_literal_is_no_cause_where_polars_allows_the_column_of_its_dtype_too() {
        // Each holds a literal at the location the tables refused, as a root or an argument.
        // Polars allows the subexpression for another cause. The causes are a branch no row takes,
        // a sort key that is a scalar, a key that is wholly a scalar and a panic. The literal
        // replaced by a column of its dtype is allowed all the same, so it is not why, and a case
        // of the other causes is excused by theirs alone.
        for name in [
            "stricter-a-literal-compared-in-a-then-no-row-takes.case",
            "stricter-a-literal-compared-in-a-then-no-row-takes-in-a-join-key.case",
            "stricter-a-literal-compared-in-a-sort-key-of-one-value.case",
        ] {
            assert_eq!(excused_by_kept(name), vec![], "{name}");
        }
        assert_eq!(
            excused_by_kept("uncovered-a-scalar-in-a-key--a-literal-in-the-key.case"),
            vec![Limit::AScalarInAKey]
        );
        assert_eq!(
            excused_by_kept("uncovered-a-panic--a-literal-in-a-sort-key.case"),
            vec![Limit::APanic]
        );
    }

    #[test]
    fn a_literal_nested_in_an_operand_of_the_refused_call_is_excused_where_a_column_is_refused() {
        // Polars folds the arithmetic with the literal into a null in three expressions. They are
        // `a <= b / lit(null, Int64)`, `h > a * lit(null, Duration)` and
        // `g == null - lit(null, List(Int64))`. Polars thus never gets a value of the dtype that
        // the tables refuse the comparison for. Every literal the operand holds is a column
        // in the case run again, and the root of the operand is not the only one. A
        // condition of three branches stands for a column as one of one does.
        for name in [
            "uncovered-a-literal--given-to-a-call-of-an-operand.case",
            "uncovered-a-literal--given-to-a-call-of-an-operand-of-a-comparison-with-text.case",
            "uncovered-a-literal--a-literal-given-to-a-call-after-a-literal.case",
            "uncovered-a-literal--a-condition-of-three-branches.case",
        ] {
            assert_eq!(excused_by_kept(name), vec![Limit::ALiteral], "{name}");
        }
    }

    #[test]
    fn a_literal_nested_in_an_operand_is_no_cause_where_polars_allows_the_column_of_its_dtype_too()
    {
        // `sort(by=(a <= b / lit(null, Int64)).len())`: the key is a scalar, which Polars
        // drops whatever the comparison holds, so the column in the literal's place is allowed
        // as well and the literal is not why. A probe of the comparison settles it.
        assert_eq!(
            excused_by_kept(
                "stricter-a-literal-given-to-a-call-of-an-operand-in-a-sort-key-of-one-value.case"
            ),
            vec![]
        );
    }

    #[test]
    fn what_follows_an_aggregate_compared_with_the_length_of_a_literal_over_a_window_is_no_limit() {
        // `a.min() <= 1.len().over(order_by=[true])` then `.total_days()`: Polars
        // takes the length of a literal over a window for a constant, and does not
        // evaluate what follows the comparison of a value with it, where the tables
        // refuse a `Boolean`. That is a subexpression Polars skips, which a probe settles
        // and no limit excuses, however the expression is made.
        let window = |length: &str, order_by: Expression| {
            expression_of(
                literal(),
                vec![
                    call(length, Vec::new()),
                    call("Expr.over", vec![("order_by", many(vec![order_by]))]),
                ],
            )
        };
        let item = |operand: Expression| {
            select(vec![expression_of(
                column("a"),
                vec![
                    call("Expr.min", Vec::new()),
                    compared_with("Expr.le", operand),
                    call("Expr.dt.total_days", Vec::new()),
                ],
            )])
        };
        let constant = || expression_from(literal(), &[]);
        for (name, operand) in [
            ("the length of a literal", window("Expr.len", constant())),
            ("a sum", window("Expr.sum", constant())),
            (
                "a window by a column",
                window("Expr.len", expression_from(column("k"), &[])),
            ),
            ("no window", expression_from(literal(), &["Expr.len"])),
        ] {
            assert_eq!(
                tables_refuse(
                    &item(operand),
                    method_location_of("exprs", 0, 2),
                    ROWS,
                    "no"
                ),
                vec![],
                "{name}"
            );
        }
    }

    #[test]
    fn what_a_call_after_a_literal_is_given_is_excused_only_where_execution_refuses_it_and_a_literal_is_the_root_of_the_expression()
     {
        // `1.cum_sum().le(b.max())`: the tables refuse `max` of a list at execution, and Polars
        // compares it with a scalar.
        let item = expression_of(
            literal(),
            vec![
                call("Expr.cum_sum", Vec::new()),
                compared_with("Expr.le", expression_from(column("b"), &["Expr.max"])),
            ],
        );
        let case = select(vec![item]);
        let inside = at(&[
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(1),
            parameter("other"),
            Segment::Method(0),
        ]);
        // What the tables refuse when they built the step is refused.
        assert_eq!(
            tables_refuse(&case, inside, Some(TableStage::SchemaResolution), "no"),
            vec![]
        );
        // The root of no expression is a literal.
        let plain = expression_of(
            column("a"),
            vec![
                call("Expr.cum_sum", Vec::new()),
                compared_with("Expr.le", expression_from(column("b"), &["Expr.max"])),
            ],
        );
        let inside = at(&[
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(1),
            parameter("other"),
            Segment::Method(0),
        ]);
        assert_eq!(
            tables_refuse(&select(vec![plain]), inside, ROWS, "no"),
            vec![]
        );
    }

    /// What the limits make of the tables refusing `case` at `location`, at execution, for
    /// `reason`. The question is asked on a stack that Polars' query plans fit on, because the
    /// limit runs Polars again.
    fn refused_by_the_tables_at(case: &Case, location: Location, reason: &str) -> Vec<Limit> {
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(scope, || tables_refuse(case, location, ROWS, reason))
                .expect("a thread")
                .join()
                .expect("the limits are asked")
        })
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_a_cast_of_what_literals_alone_make_where_a_select_casts_it()
    {
        // The value of `from_epoch(null).str.join(ignore_nulls=false).cast(Int32)` is made of a
        // literal alone. The cast is given a null there, where the tables measured the strings of
        // the sample. The same value is cast without a failure in a select.
        assert_eq!(
            excused_by_kept("uncovered-a-group-aggregate--a-cast-of-a-function-of-literals.case"),
            vec![Limit::AGroupAggregate]
        );
        let text = "conversion from `str` to `i32` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]";
        let at_the_cast = || at(&[parameter("aggregate_function"), Segment::Method(0)]);
        let made_of = |subexpression: Expression| {
            pivot(expression_of(
                call(
                    "polars.from_epoch",
                    vec![("column", Value::Expression(subexpression))],
                ),
                vec![cast_to(Representative::Int32, Vec::new())],
            ))
        };
        // A null alone is cast as a null.
        assert_eq!(
            refused_by_the_tables_at(&made_of(expression_from(null(), &[])), at_the_cast(), text),
            vec![Limit::AGroupAggregate]
        );
        // The values of a group are no literal: the group's own values are what the tables
        // measured.
        let group = pivot(expression_of(
            call(
                "polars.from_epoch",
                vec![(
                    "column",
                    Value::Expression(expression_from(call("polars.element", Vec::new()), &[])),
                )],
            ),
            vec![cast_to(Representative::Int32, Vec::new())],
        ));
        assert_eq!(
            refused_by_the_tables_at(&group, at_the_cast(), text),
            vec![]
        );
        // A value that a select refuses to cast too is no group's: the control fails closed.
        let date = pivot(expression_of(
            call(
                "polars.date",
                vec![
                    ("year", Value::Expression(integer_literal(1))),
                    ("month", Value::Expression(integer_literal(1))),
                    ("day", Value::Expression(integer_literal(1))),
                ],
            ),
            vec![cast_to(Representative::UInt8, Vec::new())],
        ));
        assert_eq!(
            refused_by_the_tables_at(
                &date,
                at_the_cast(),
                "conversion from `date` to `u8` failed in column 'scalar' for 1 out of 1 values: [0001-01-01]"
            ),
            vec![]
        );
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_the_skew_of_a_string_literal_and_not_the_values_of_a_group()
    {
        // The string literal 1 parses into the float that a skew takes. The tables measured the
        // sample's strings, which do not parse into a float.
        assert_eq!(
            excused_by_kept("uncovered-a-group-aggregate--a-skew-of-a-literal-text.case"),
            vec![Limit::AGroupAggregate]
        );
        let text = "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]";
        let at_the_call = || at(&[parameter("aggregate_function"), Segment::Method(0)]);
        let one = || call("polars.lit", vec![("value", Value::String("1".to_owned()))]);
        for entry in ["Expr.skew", "Expr.kurtosis"] {
            let case = pivot(expression_of(one(), vec![call(entry, Vec::new())]));
            assert_eq!(
                refused_by_the_tables_at(&case, at_the_call(), text),
                vec![Limit::AGroupAggregate],
                "{entry}"
            );
            // The values of a group are no literal: they are what the tables measured.
            let group = pivot(expression_of(
                call("polars.element", Vec::new()),
                vec![call(entry, Vec::new())],
            ));
            assert_eq!(
                refused_by_the_tables_at(&group, at_the_call(), text),
                vec![],
                "{entry}"
            );
        }
        // Where a null string is added to the values of a group, they are nulls, which cast. The
        // skew reads them as a cast does. For this reason, the root of the expression that the skew
        // follows need not be a literal.
        let string_dtype = DocumentDtype::new(
            Representative::String.example_dtype(),
            TimeZonePolicy::Validate,
        )
        .expect("a dtype");
        let null_string = call(
            "polars.lit",
            vec![
                ("value", Value::Boolean(None)),
                ("dtype", Value::Dtype(string_dtype)),
            ],
        );
        let summed = pivot(expression_of(
            call("polars.element", Vec::new()),
            vec![
                compared_with("Expr.add", expression_from(null_string, &[])),
                call("Expr.skew", Vec::new()),
            ],
        ));
        let at_the_skew = at(&[parameter("aggregate_function"), Segment::Method(1)]);
        assert_eq!(
            excused_by_kept("uncovered-a-group-aggregate--a-skew-of-a-sum-with-a-null-text.case"),
            vec![Limit::AGroupAggregate]
        );
        assert_eq!(
            refused_by_the_tables_at(&summed, at_the_skew, text),
            vec![Limit::AGroupAggregate]
        );
        // A call that does not cast what it follows is refused for it by no kernel of a group.
        let running = pivot(expression_of(one(), vec![call("Expr.cum_sum", Vec::new())]));
        assert_eq!(
            refused_by_the_tables_at(&running, at_the_call(), text),
            vec![]
        );
    }

    /// A pivot of the column `a`, of dtype `receiver`, whose aggregate is `aggregate`.
    fn pivot_of(receiver: Representative, aggregate: Expression) -> Case {
        Case {
            receiver,
            ..pivot(aggregate)
        }
    }

    fn string_literal_call(string: &str) -> Call {
        call(
            "polars.lit",
            vec![("value", Value::String(string.to_owned()))],
        )
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_numeric_strings_a_group_makes_and_no_others() {
        // A count or an index is numeric whatever the group holds. A fill with a string casts it to
        // a string. That string parses into the dtype it casts to. The tables measured the sample's
        // strings, which do not parse into a numeric dtype.
        for kept in [
            "uncovered-a-group-aggregate--text-made-of-a-count.case",
            "uncovered-a-group-aggregate--text-made-of-positions.case",
        ] {
            assert_eq!(
                excused_by_kept(kept),
                vec![Limit::AGroupAggregate],
                "{kept}"
            );
        }
        let text = "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]";
        let filled = |making: &str| {
            vec![
                call(making, Vec::new()),
                call(
                    "Expr.fill_null",
                    vec![(
                        "value",
                        Value::Expression(expression_of(string_literal_call("1d"), Vec::new())),
                    )],
                ),
                call("Expr.skew", Vec::new()),
            ]
        };
        let at_the_skew = || at(&[parameter("aggregate_function"), Segment::Method(2)]);
        let at_the_call =
            |method: usize| at(&[parameter("aggregate_function"), Segment::Method(method)]);
        for making in [
            "Expr.count",
            "Expr.len",
            "Expr.n_unique",
            "Expr.null_count",
            "Expr.arg_sort",
            "Expr.arg_max",
            "Expr.rle_id",
        ] {
            let case = pivot(expression_of(
                call("polars.element", Vec::new()),
                filled(making),
            ));
            assert_eq!(
                refused_by_the_tables_at(&case, at_the_skew(), text),
                vec![Limit::AGroupAggregate],
                "{making}"
            );
        }
        // The strings of the values themselves are the sample's, which the tables measured.
        let values = pivot(expression_of(
            call("polars.element", Vec::new()),
            filled("Expr.reverse"),
        ));
        assert_eq!(
            refused_by_the_tables_at(&values, at_the_skew(), text),
            vec![]
        );
        // The string must be made of the count. A count alone and a fill with a numeric value still
        // give the sample's strings, or no string. So does a fill with a string before the count.
        let skewed = |methods: Vec<Call>| {
            let at = methods.len();
            let mut all = methods;
            all.push(call("Expr.skew", Vec::new()));
            (
                pivot(expression_of(call("polars.element", Vec::new()), all)),
                at_the_call(at),
            )
        };
        let fill_with = |value: Call| {
            call(
                "Expr.fill_null",
                vec![("value", Value::Expression(expression_of(value, Vec::new())))],
            )
        };
        let one = || call("polars.lit", vec![("value", Value::Integer(1))]);
        for (what, methods) in [
            ("a count and no fill", vec![call("Expr.count", Vec::new())]),
            (
                "a fill with a string before the count",
                vec![
                    fill_with(string_literal_call("1d")),
                    call("Expr.count", Vec::new()),
                ],
            ),
            (
                "a fill with a numeric value after the count",
                vec![call("Expr.count", Vec::new()), fill_with(one())],
            ),
            (
                "a count, a calculation, and no fill",
                vec![
                    call("Expr.count", Vec::new()),
                    compared_with("Expr.add", expression_of(one(), Vec::new())),
                ],
            ),
        ] {
            let (case, location) = skewed(methods);
            assert_eq!(
                refused_by_the_tables_at(&case, location, text),
                vec![],
                "{what}"
            );
        }
        // A count, a fill with a string and then another call that keeps the string, is still the
        // count's.
        let (kept_on, location) = skewed(vec![
            call("Expr.count", Vec::new()),
            fill_with(string_literal_call("1d")),
            call("Expr.reverse", Vec::new()),
        ]);
        assert_eq!(
            refused_by_the_tables_at(&kept_on, location, text),
            vec![Limit::AGroupAggregate]
        );
        // A count after the cast makes nothing that is cast.
        let after = pivot(expression_of(
            call("polars.element", Vec::new()),
            vec![
                call("Expr.skew", Vec::new()),
                call("Expr.count", Vec::new()),
            ],
        ));
        assert_eq!(
            refused_by_the_tables_at(
                &after,
                at(&[parameter("aggregate_function"), Segment::Method(0)]),
                text
            ),
            vec![]
        );
        // Only a failed cast of a string is this: a count is no cause of another refusal.
        let other = "conversion from `bool` to `f64` failed in column 'a' for 2 out of 3 values: [true, false]";
        let counted = pivot(expression_of(
            call("polars.element", Vec::new()),
            filled("Expr.count"),
        ));
        assert_eq!(
            refused_by_the_tables_at(&counted, at_the_skew(), other),
            vec![]
        );
        // A select has no group whose kernels read the string.
        let selected = select(vec![expression_of(column("a"), filled("Expr.count"))]);
        assert_eq!(
            refused_by_the_tables_at(
                &selected,
                at(&[parameter("exprs"), Segment::Item(0), Segment::Method(2)]),
                text
            ),
            vec![]
        );
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_a_cast_of_a_bitwise_call_given_a_null_of_integers() {
        // `element().n_unique().or_(null).cast(Null)`: a bitwise call of integers given the null
        // literal is a null in each row, which a cast to the dtype Null takes, where the tables
        // measured the count's values, which it cannot.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-group-aggregate--a-cast-of-a-bitwise-call-given-a-null.case"
            ),
            vec![Limit::AGroupAggregate]
        );
        let cast = |methods: Vec<Call>| {
            let mut all = methods;
            all.push(cast_to(Representative::Null, Vec::new()));
            excused_by(&pivot(expression_of(
                call("polars.element", Vec::new()),
                all,
            )))
        };
        let or_null = || {
            call(
                "Expr.or_",
                vec![(
                    "others",
                    Value::List(vec![Value::Expression(expression_from(null(), &[]))]),
                )],
            )
        };
        // The call that gives no null is no cause of the failed cast: another call of
        // integers is not asked.
        assert!(!cast(vec![call("Expr.sum", Vec::new())]).contains(&Limit::AGroupAggregate));
        // A bitwise call after the count that is given another value is not a null.
        let given_a_count = call(
            "Expr.or_",
            vec![(
                "others",
                Value::List(vec![Value::Expression(expression_from(
                    column("a"),
                    &["Expr.n_unique"],
                ))]),
            )],
        );
        assert!(
            !cast(vec![call("Expr.n_unique", Vec::new()), given_a_count])
                .contains(&Limit::AGroupAggregate)
        );
        assert!(
            cast(vec![call("Expr.n_unique", Vec::new()), or_null()])
                .contains(&Limit::AGroupAggregate)
        );
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_a_date_written_as_digits_and_for_no_other_format() {
        // In `element().dt.to_string("%Y").skew()`, the year of a date formatted alone parses into
        // a numeric dtype. The tables measured the sample's strings, which do not parse into one.
        assert_eq!(
            excused_by_kept("uncovered-a-group-aggregate--a-date-written-as-digits.case"),
            vec![Limit::AGroupAggregate]
        );
        let text = "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]";
        let written = |entry: &str, format: &str, receiver: Representative| {
            let case = pivot_of(
                receiver,
                expression_of(
                    call("polars.element", Vec::new()),
                    vec![
                        call(entry, vec![("format", Value::String(format.to_owned()))]),
                        call("Expr.skew", Vec::new()),
                    ],
                ),
            );
            refused_by_the_tables_at(
                &case,
                at(&[parameter("aggregate_function"), Segment::Method(1)]),
                text,
            )
        };
        // A running maximum or minimum picks one of the values, so the string still parses into a
        // numeric dtype.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-group-aggregate--a-date-written-as-digits--kept-by-a-running-maximum.case"
            ),
            vec![Limit::AGroupAggregate]
        );
        for keeping in ["Expr.cum_max", "Expr.cum_min"] {
            let case = pivot_of(
                Representative::Date,
                expression_of(
                    call("polars.element", Vec::new()),
                    vec![
                        call(
                            "Expr.dt.to_string",
                            vec![("format", Value::String("%Y".to_owned()))],
                        ),
                        call(keeping, Vec::new()),
                        call("Expr.skew", Vec::new()),
                    ],
                ),
            );
            assert_eq!(
                refused_by_the_tables_at(
                    &case,
                    at(&[parameter("aggregate_function"), Segment::Method(2)]),
                    text
                ),
                vec![Limit::AGroupAggregate],
                "{keeping}"
            );
        }
        for entry in ["Expr.dt.to_string", "Expr.dt.strftime"] {
            for format in ["%Y", "%Y%m%d", "%H%M%S", "20%y"] {
                assert_eq!(
                    written(entry, format, Representative::Date),
                    vec![Limit::AGroupAggregate],
                    "{entry} {format}"
                );
            }
            // The string of a format with a name or a separator does not parse into a numeric
            // dtype.
            for format in ["%Y-%m-%d", "%b", "%Y %m", "%A", ""] {
                assert_eq!(
                    written(entry, format, Representative::Date),
                    vec![],
                    "{entry} {format}"
                );
            }
        }
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_the_strings_of_the_numeric_values_of_a_group_and_for_no_other()
     {
        // The values of a numeric group, cast to `String`, parse into numeric values again. The
        // tables measured the sample's strings, which do not.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-group-aggregate--text-made-of-the-numbers-of-a-group.case"
            ),
            vec![Limit::AGroupAggregate]
        );
        let text = "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]";
        let expression_after = |receiver: Representative, methods: Vec<Call>| {
            pivot_of(
                receiver,
                expression_of(call("polars.element", Vec::new()), methods),
            )
        };
        let cast_to_string = || cast_to(Representative::String, Vec::new());
        let at_the_call =
            |method: usize| at(&[parameter("aggregate_function"), Segment::Method(method)]);
        for entry in ["Expr.skew", "Expr.kurtosis"] {
            for receiver in [
                Representative::Int8,
                Representative::UInt64,
                Representative::Float64,
            ] {
                let case =
                    expression_after(receiver, vec![cast_to_string(), call(entry, Vec::new())]);
                assert_eq!(
                    refused_by_the_tables_at(&case, at_the_call(1), text),
                    vec![Limit::AGroupAggregate],
                    "{entry} of {receiver}"
                );
            }
            // The values of a group that are not numeric have the strings the tables measured.
            for receiver in [
                Representative::Date,
                Representative::String,
                Representative::Boolean,
            ] {
                let case =
                    expression_after(receiver, vec![cast_to_string(), call(entry, Vec::new())]);
                assert_eq!(
                    refused_by_the_tables_at(&case, at_the_call(1), text),
                    vec![],
                    "{entry} of {receiver}"
                );
            }
        }
        // Calls that keep every string of the numeric values may stand between the two casts.
        // Examples are a fill forward, a reverse and a pick of one of them.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-group-aggregate--text-made-of-the-numbers-of-a-group--kept-by-a-fill.case"
            ),
            vec![Limit::AGroupAggregate]
        );
        for keeping in [
            "Expr.forward_fill",
            "Expr.backward_fill",
            "Expr.reverse",
            "Expr.sort",
            "Expr.drop_nulls",
            "Expr.first",
            "Expr.last",
            "Expr.min",
            "Expr.max",
        ] {
            let case = expression_after(
                Representative::Int8,
                vec![
                    cast_to_string(),
                    call(keeping, Vec::new()),
                    call("Expr.skew", Vec::new()),
                ],
            );
            assert_eq!(
                refused_by_the_tables_at(&case, at_the_call(2), text),
                vec![Limit::AGroupAggregate],
                "{keeping}"
            );
        }
        // A fill with a null of dtype `String` gives the numeric values the dtype `String` as a
        // cast does.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-group-aggregate--text-made-of-the-numbers-of-a-group--by-a-fill.case"
            ),
            vec![Limit::AGroupAggregate]
        );
        let fill_string = || {
            call(
                "Expr.fill_nan",
                vec![(
                    "value",
                    Value::Expression(expression_of(string_literal_call("1d"), Vec::new())),
                )],
            )
        };
        let filled = expression_after(
            Representative::Int8,
            vec![fill_string(), call("Expr.skew", Vec::new())],
        );
        assert_eq!(
            refused_by_the_tables_at(&filled, at_the_call(1), text),
            vec![Limit::AGroupAggregate]
        );
        let filled_dates = expression_after(
            Representative::Date,
            vec![fill_string(), call("Expr.skew", Vec::new())],
        );
        assert_eq!(
            refused_by_the_tables_at(&filled_dates, at_the_call(1), text),
            vec![]
        );
        // The string is the cast's only where it follows the values and what stands between keeps
        // each of them: a call before the cast, one between that changes the string, or another
        // cast is the sample's.
        let numbers = Representative::Int8;
        let reversed = expression_after(
            numbers,
            vec![
                call("Expr.reverse", Vec::new()),
                cast_to_string(),
                call("Expr.skew", Vec::new()),
            ],
        );
        assert_eq!(
            refused_by_the_tables_at(&reversed, at_the_call(2), text),
            vec![]
        );
        let upper = expression_after(
            numbers,
            vec![
                cast_to_string(),
                call("Expr.str.to_uppercase", Vec::new()),
                call("Expr.skew", Vec::new()),
            ],
        );
        assert_eq!(
            refused_by_the_tables_at(&upper, at_the_call(2), text),
            vec![]
        );
        let to_date = expression_after(
            numbers,
            vec![
                cast_to(Representative::Date, Vec::new()),
                call("Expr.skew", Vec::new()),
            ],
        );
        assert_eq!(
            refused_by_the_tables_at(&to_date, at_the_call(1), text),
            vec![]
        );
        // A select has no group.
        let selected = select(vec![expression_of(
            column("a"),
            vec![cast_to_string(), call("Expr.skew", Vec::new())],
        )]);
        assert_eq!(
            refused_by_the_tables_at(
                &selected,
                at(&[parameter("exprs"), Segment::Item(0), Segment::Method(1)]),
                text
            ),
            vec![]
        );
    }

    #[test]
    fn numeric_strings_in_a_pivot_are_excused_for_a_failed_cast_of_a_string_and_no_other_reason() {
        // The gates excuse the failed cast of a string for the string of a count and of the numeric
        // values of a group. That string parses into a numeric dtype. The same expressions refused
        // for a cast of another dtype, or for another objection, are no such string's.
        let fill = || {
            call(
                "Expr.fill_null",
                vec![(
                    "value",
                    Value::Expression(expression_of(string_literal_call("1d"), Vec::new())),
                )],
            )
        };
        let counted = || {
            pivot(expression_of(
                call("polars.element", Vec::new()),
                vec![
                    call("Expr.count", Vec::new()),
                    fill(),
                    call("Expr.skew", Vec::new()),
                ],
            ))
        };
        let cast = || {
            pivot_of(
                Representative::Int8,
                expression_of(
                    call("polars.element", Vec::new()),
                    vec![
                        cast_to(Representative::String, Vec::new()),
                        call("Expr.skew", Vec::new()),
                    ],
                ),
            )
        };
        let reasons = [
            (
                "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]",
                vec![Limit::AGroupAggregate],
            ),
            (
                "conversion from `str` to `i8` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]",
                vec![Limit::AGroupAggregate],
            ),
            (
                "conversion from `bool` to `f64` failed in column 'a' for 2 out of 3 values: [true, false]",
                vec![],
            ),
            (
                "conversion from `i64` to `f64` failed in column 'a' for 1 out of 3 values: [1]",
                vec![],
            ),
            (
                "invalid series dtype: expected `Boolean`, got `i8` for series with name `a`",
                vec![],
            ),
            (
                "the length of the values does not match that of the keys",
                vec![],
            ),
        ];
        for (reason, expected) in reasons {
            assert_eq!(
                refused_by_the_tables_at(
                    &counted(),
                    at(&[parameter("aggregate_function"), Segment::Method(2)]),
                    reason
                ),
                expected,
                "a count: {reason}"
            );
            assert_eq!(
                refused_by_the_tables_at(
                    &cast(),
                    at(&[parameter("aggregate_function"), Segment::Method(1)]),
                    reason
                ),
                expected,
                "a cast: {reason}"
            );
        }
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_a_call_after_a_shift_of_a_scalar_that_leaves_a_null() {
        // In `from_epoch(1).shift().dt.replace(month=true)`, the `Datetime` counted from a literal
        // is a scalar. A shift by one moves it away, so the call after the shift is given a null.
        // The tables measured the rows of the sample, which hold three.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-shift-that-leaves-nulls--of-a-moment-counted-from-a-literal.case"
            ),
            vec![Limit::AShiftThatLeavesNulls]
        );
        let reason = "Invalid date components (1970, 0, 1) supplied";
        let counted = || {
            call(
                "polars.from_epoch",
                vec![(
                    "column",
                    Value::Expression(expression_of(
                        call("polars.lit", vec![("value", Value::Integer(1))]),
                        Vec::new(),
                    )),
                )],
            )
        };
        let replacing = call(
            "Expr.dt.replace",
            vec![(
                "month",
                Value::Expression(expression_of(
                    call("polars.lit", vec![("value", Value::Integer(0))]),
                    Vec::new(),
                )),
            )],
        );
        let shifted_by = |n: i64| {
            call(
                "Expr.shift",
                vec![("n", Value::Expression(integer_literal(n)))],
            )
        };
        // A shift by zero leaves the value, and the call after it gets it. Another limit, for the
        // components of a date, may excuse this as it does `0`.
        for (n, leaves_a_null) in [(1, true), (-1, true), (2, true), (0, false)] {
            let case = pivot(expression_of(
                counted(),
                vec![shifted_by(n), replacing.clone()],
            ));
            assert_eq!(
                refused_by_the_tables_at(
                    &case,
                    at(&[parameter("aggregate_function"), Segment::Method(1)]),
                    reason
                )
                .contains(&Limit::AShiftThatLeavesNulls),
                leaves_a_null,
                "a shift by {n}"
            );
        }
        // No shift leaves the `Datetime` as it is.
        let unshifted = pivot(expression_of(counted(), vec![replacing]));
        assert!(
            !refused_by_the_tables_at(
                &unshifted,
                at(&[parameter("aggregate_function"), Segment::Method(0)]),
                reason
            )
            .contains(&Limit::AShiftThatLeavesNulls)
        );
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_a_cast_of_what_a_column_of_nulls_is_compared_with() {
        // The values of a group of a column of the dtype Null are nulls, which a comparison leaves
        // null and a cast casts, where the tables measured the comparison of a column that holds
        // values, whose booleans cannot become nulls.
        assert_eq!(
            excused_by_kept("uncovered-a-group-aggregate--a-cast-of-a-comparison-of-nulls.case"),
            vec![Limit::AGroupAggregate]
        );
        let reason = "conversion from `bool` to `null` failed in column 'a' for 2 out of 3 values: [true, false]";
        let at_the_cast = || at(&[parameter("aggregate_function"), Segment::Method(1)]);
        let cast_after = |method: Call, receiver: Representative| {
            pivot_of(
                receiver,
                expression_of(
                    call("polars.element", Vec::new()),
                    vec![method, cast_to(Representative::Null, Vec::new())],
                ),
            )
        };
        for id in ["Expr.ne", "Expr.eq", "Expr.lt", "Expr.add", "Expr.sub"] {
            let compared =
                || compared_with(id, expression_of(string_literal_call("1d"), Vec::new()));
            assert_eq!(
                refused_by_the_tables_at(
                    &cast_after(compared(), Representative::Null),
                    at_the_cast(),
                    reason
                ),
                vec![Limit::AGroupAggregate],
                "{id}"
            );
            // A column that holds values has the booleans the tables measured.
            assert_eq!(
                refused_by_the_tables_at(
                    &cast_after(compared(), Representative::Date),
                    at_the_cast(),
                    reason
                ),
                vec![],
                "{id} of dates"
            );
        }
        // What picks or orders the nulls leaves nulls: the first or the last of them, the smallest
        // or the largest, and the nulls in another order.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-group-aggregate--a-cast-of-a-comparison-of-nulls--through-a-last.case"
            ),
            vec![Limit::AGroupAggregate]
        );
        for id in [
            "Expr.first",
            "Expr.last",
            "Expr.min",
            "Expr.max",
            "Expr.reverse",
            "Expr.sort",
        ] {
            let case = pivot_of(
                Representative::Null,
                expression_of(
                    call("polars.element", Vec::new()),
                    vec![
                        compared_with(
                            "Expr.ne",
                            expression_of(string_literal_call("1d"), Vec::new()),
                        ),
                        call(id, Vec::new()),
                        cast_to(Representative::Null, Vec::new()),
                    ],
                ),
            );
            assert_eq!(
                refused_by_the_tables_at(
                    &case,
                    at(&[parameter("aggregate_function"), Segment::Method(2)]),
                    reason
                ),
                vec![Limit::AGroupAggregate],
                "{id}"
            );
        }
        // A cast of the nulls is a column of nulls of the dtype it casts to, which a cast
        // that follows is given as nulls.
        assert_eq!(
            excused_by_kept("uncovered-a-group-aggregate--text-made-of-a-column-of-nulls.case"),
            vec![Limit::AGroupAggregate]
        );
        let string_of_nulls = pivot_of(
            Representative::Null,
            expression_of(
                call("polars.element", Vec::new()),
                vec![
                    cast_to(Representative::String, Vec::new()),
                    call("Expr.skew", Vec::new()),
                ],
            ),
        );
        assert_eq!(
            refused_by_the_tables_at(
                &string_of_nulls,
                at(&[parameter("aggregate_function"), Segment::Method(1)]),
                "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]"
            ),
            vec![Limit::AGroupAggregate]
        );
        // A call that counts them leaves a count, which is not a null to keep.
        let counted = pivot_of(
            Representative::Null,
            expression_of(
                call("polars.element", Vec::new()),
                vec![
                    compared_with(
                        "Expr.ne",
                        expression_of(string_literal_call("1d"), Vec::new()),
                    ),
                    call("Expr.count", Vec::new()),
                    cast_to(Representative::Null, Vec::new()),
                ],
            ),
        );
        assert_eq!(
            refused_by_the_tables_at(
                &counted,
                at(&[parameter("aggregate_function"), Segment::Method(2)]),
                reason
            ),
            vec![]
        );
        // A call that gives a value for a null, as the test for one, leaves booleans to cast.
        assert_eq!(
            refused_by_the_tables_at(
                &cast_after(call("Expr.is_null", Vec::new()), Representative::Null),
                at_the_cast(),
                reason
            ),
            vec![]
        );
        // The cast is the first method: there is no comparison that leaves the nulls null.
        let bare = pivot_of(
            Representative::Null,
            expression_of(
                call("polars.element", Vec::new()),
                vec![cast_to(Representative::Null, Vec::new())],
            ),
        );
        assert_eq!(
            refused_by_the_tables_at(
                &bare,
                at(&[parameter("aggregate_function"), Segment::Method(0)]),
                reason
            ),
            vec![]
        );
    }

    #[test]
    fn the_functions_that_make_a_scalar_of_literals_are_the_ones_the_catalogue_holds_and_named() {
        // A function that gives many values of literals, as a range of dates would, must not be
        // excused as a scalar: a new function of the catalogue fails here until it is decided.
        // The functions that count their values from their arguments make many values, so none of
        // them is a function of literals.
        let mut counted: Vec<&str> = dageist_catalog::entries()
            .iter()
            .filter(|entry| entry.applies() == dageist_catalog::Applies::Function)
            .filter(|entry| dageist_catalog::Counting::of(entry, &[]).is_some())
            .map(|entry| entry.id().as_str())
            .collect();
        counted.sort_unstable();
        assert_eq!(
            counted,
            [
                "polars.arg_where",
                "polars.date_range",
                "polars.datetime_range",
                "polars.int_range",
                "polars.linear_space",
                "polars.ones",
                "polars.repeat",
                "polars.time_range",
                "polars.zeros",
            ]
        );
        // The roots that read the table, its columns by name or by index and the index of its
        // rows, are none of the functions of literals either: they give the table's own values.
        let mut functions: Vec<&str> = dageist_catalog::entries()
            .iter()
            .filter(|entry| entry.applies() == dageist_catalog::Applies::Function)
            .filter(|entry| dageist_catalog::Counting::of(entry, &[]).is_none())
            .map(|entry| entry.id().as_str())
            .filter(|id| {
                !matches!(
                    *id,
                    "polars.all"
                        | "polars.col"
                        | "polars.element"
                        | "polars.exclude"
                        | "polars.field"
                        | "polars.first"
                        | "polars.last"
                        | "polars.nth"
                        | "polars.row_index"
                )
            })
            .collect();
        functions.sort_unstable();
        assert_eq!(functions, FUNCTIONS_OF_LITERALS);
        // The value is of literals alone where no column is given to the function.
        let subexpression = |root: Call| Value::Expression(expression_of(root, Vec::new()));
        let one = || call("polars.lit", vec![("value", Value::Integer(1))]);
        let of_literals = call("polars.datetime", vec![("year", subexpression(one()))]);
        let of_a_column = call(
            "polars.datetime",
            vec![("year", subexpression(column("a")))],
        );
        assert!(is_a_value_of_literals_alone(&of_literals));
        assert!(!is_a_value_of_literals_alone(&of_a_column));
        // A column and a condition are no function of literals.
        assert!(!is_a_value_of_literals_alone(&column("a")));
    }

    /// `datetime(2000, 1, 1, time_zone=zone)`, a `Datetime` of a scalar.
    fn a_datetime_in(zone: &str) -> Call {
        let subexpression = |number: i64| {
            Value::Expression(expression_of(
                call("polars.lit", vec![("value", Value::Integer(number))]),
                Vec::new(),
            ))
        };
        call(
            "polars.datetime",
            vec![
                ("year", subexpression(2000)),
                ("month", subexpression(1)),
                ("day", subexpression(1)),
                ("time_zone", Value::TimeZone(Some(zone.to_owned()))),
            ],
        )
    }

    /// The integer `1` as a `Datetime` in UTC, a fill for a shift.
    fn a_fill_in_utc() -> Value {
        let dtype = DocumentDtype::parse(
            "Datetime(time_unit='us', time_zone='UTC')",
            TimeZonePolicy::Validate,
        )
        .expect("a dtype");
        Value::Expression(expression_of(
            call(
                "polars.lit",
                vec![("value", Value::Integer(1)), ("dtype", Value::Dtype(dtype))],
            ),
            Vec::new(),
        ))
    }

    fn shifted_with(fill: Value) -> Call {
        call("Expr.shift", vec![("fill_value", fill)])
    }

    fn convert_to(zone: &str) -> Call {
        call(
            "Expr.dt.convert_time_zone",
            vec![("time_zone", Value::TimeZone(Some(zone.to_owned())))],
        )
    }

    fn slugs(limits: Vec<Limit>) -> Vec<&'static str> {
        limits.into_iter().map(Limit::slug).collect()
    }

    #[test]
    fn a_shift_of_a_scalar_datetime_filled_in_another_time_zone_is_excused_and_a_shift_of_rows_is_not()
     {
        // Polars shifts a `Datetime` scalar with the value that fills it, whatever time zone the
        // fill is in. It panics for a `Datetime` column. Thus the rule that the time zones be the
        // same is stricter than Polars for a scalar receiver.
        const SLUG: &str = "a-datetime-of-one-value-filled-in-another-time-zone";
        let reason = "Etc/GMT-1 and UTC";
        for kept in [
            "uncovered-a-datetime-of-one-value-filled-in-another-time-zone.case",
            "uncovered-a-datetime-of-one-value-filled-in-another-time-zone--in-a-select.case",
        ] {
            assert_eq!(slugs(excused_by_kept(kept)), vec![SLUG], "{kept}");
        }
        let refused = |expression: Expression, at: usize| {
            rule_refuses(
                &select(vec![expression]),
                method_location_of("exprs", 0, at),
                "moments-share-a-zone",
                reason,
            )
        };
        // A `Datetime` made of literals, and the scalar that an aggregate of a column gives.
        assert_eq!(
            slugs(refused(
                expression_of(a_datetime_in("+01:00"), vec![shifted_with(a_fill_in_utc())]),
                0
            )),
            vec![SLUG]
        );
        assert_eq!(
            slugs(refused(
                expression_of(
                    column("b"),
                    vec![
                        convert_to("Europe/Berlin"),
                        call("Expr.max", Vec::new()),
                        shifted_with(a_fill_in_utc()),
                    ]
                ),
                2
            )),
            vec![SLUG]
        );
        // A `Datetime` column is panicked on by Polars, which the rule is right to refuse.
        assert_eq!(
            slugs(refused(
                expression_of(
                    column("b"),
                    vec![convert_to("Europe/Berlin"), shifted_with(a_fill_in_utc())]
                ),
                1
            )),
            Vec::<&str>::new()
        );
        // Many values from a literal are no scalar either.
        assert_eq!(
            slugs(refused(
                expression_of(
                    a_datetime_in("+01:00"),
                    vec![
                        compared_with("Expr.add", expression_from(column("b"), &[])),
                        shifted_with(a_fill_in_utc()),
                    ]
                ),
                1
            )),
            Vec::<&str>::new()
        );
        // Polars refuses another call with operands in two time zones, and that call is no shift.
        assert_eq!(
            slugs(refused(
                expression_of(
                    a_datetime_in("+01:00"),
                    vec![compared_with(
                        "Expr.eq",
                        match a_fill_in_utc() {
                            Value::Expression(fill) => fill,
                            other => panic!("{other:?}"),
                        }
                    )]
                ),
                0
            )),
            Vec::<&str>::new()
        );
        // Another rule that refuses a shift is no zone rule.
        assert_eq!(
            slugs(rule_refuses(
                &select(vec![expression_of(
                    a_datetime_in("+01:00"),
                    vec![shifted_with(a_fill_in_utc())]
                )]),
                method_location_of("exprs", 0, 0),
                "pivot-aggregate-gives-one-value",
                reason
            )),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_string_literal_beside_another_literal_is_a_part_polars_casts_and_a_column_beside_it_is_not()
     {
        // `datetime(..).dt.replace(month=lit("1"), minute=lit(true))` in a pivot's aggregate:
        // Polars casts the string literal at schema resolution, and the tables refused the strings
        // of the sample's column. With each subexpression made `x` it refuses the string, so it
        // evaluates it.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-date-component-that-depends-on-the-rows--a-text-literal-beside-another-literal-in-a-pivot.case"
            ),
            vec![Limit::ADateComponentThatDependsOnTheRows]
        );
        let text = "conversion from `str` to `i8` failed in column 'b' for 2 out of 3 values: [\"1d\", \"2d\"]";
        let at_the_replace = || at(&[parameter("aggregate_function"), Segment::Method(0)]);
        let replacing = |minute: Expression| {
            let string_literal = call("polars.lit", vec![("value", Value::String("1".to_owned()))]);
            pivot(expression_of(
                call("polars.element", Vec::new()),
                vec![call(
                    "Expr.dt.replace",
                    vec![
                        (
                            "month",
                            Value::Expression(expression_of(string_literal, Vec::new())),
                        ),
                        ("minute", Value::Expression(minute)),
                    ],
                )],
            ))
        };
        assert_eq!(
            refused_by_the_tables_at(&replacing(integer_literal(1)), at_the_replace(), text),
            vec![Limit::ADateComponentThatDependsOnTheRows]
        );
        // A subexpression that is a column is cast where Polars evaluates it, which the control for
        // a string literal does not show.
        assert_eq!(
            refused_by_the_tables_at(
                &replacing(expression_from(column("b"), &[])),
                at_the_replace(),
                text
            ),
            vec![]
        );
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_a_duration_of_a_string_and_a_select_is_not() {
        // The kernels of a group make a `Duration` of a string literal, where a select refuses it
        // for the dtype of the seconds.
        assert_eq!(
            excused_by_kept("uncovered-a-group-aggregate--a-function-given-text.case"),
            vec![Limit::AGroupAggregate]
        );
        let seconds = expression_of(
            call("polars.lit", vec![("value", Value::String("1".to_owned()))]),
            Vec::new(),
        );
        let duration = call(
            "polars.duration",
            vec![("seconds", Value::Expression(seconds))],
        );
        let reason = "expected integer or float dtype, (got str) in input 4 of duration";
        let selected = select(vec![expression_of(duration.clone(), Vec::new())]);
        assert_eq!(
            tables_refuse(
                &selected,
                at(&[parameter("exprs"), Segment::Item(0), Segment::Root]),
                Some(TableStage::SchemaResolution),
                reason
            ),
            vec![]
        );
    }

    #[test]
    fn a_pivot_aggregate_is_excused_for_a_fill_by_a_strategy_and_for_a_replacement_in_an_empty_table()
     {
        let case = pivot(expression_from(column("a"), &["Expr.forward_fill"]));
        let at_the_call = at(&[parameter("aggregate_function"), Segment::Method(0)]);
        // The kernels of a group fill a list that select does not.
        assert_eq!(
            tables_refuse(
                &case,
                at_the_call,
                Some(TableStage::Execution),
                "fill null strategy not yet supported for dtype: list[i64]"
            ),
            vec![Limit::AGroupAggregate]
        );
        assert_eq!(
            tables_refuse(
                &case,
                at(&[parameter("aggregate_function"), Segment::Method(0)]),
                Some(TableStage::Execution),
                "fill-null strategy Mean is not supported"
            ),
            vec![Limit::AGroupAggregate]
        );
        // The schema of a call that Polars does not compare with its rows in a group's kernels.
        assert_eq!(
            tables_refuse(
                &case,
                at(&[parameter("aggregate_function"), Segment::Method(0)]),
                Some(TableStage::Execution),
                "the schema says Float16 and the rows give Struct(x: Float16, y: Float16)"
            ),
            vec![Limit::AGroupAggregate]
        );
        // A cast of a literal that parses into the dtype succeeds, where the sample's string, which
        // the tables measured, does not.
        let literal = pivot(expression_of(
            call("polars.lit", vec![("value", Value::Integer(1))]),
            vec![cast_to(Representative::UInt16, Vec::new())],
        ));
        assert_eq!(
            tables_refuse(
                &literal,
                at(&[parameter("aggregate_function"), Segment::Method(0)]),
                Some(TableStage::Execution),
                "conversion from `str` to `u16` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]"
            ),
            vec![Limit::AGroupAggregate]
        );
        // A cast of a comparison, or an arithmetic, with a null casts the nulls it is.
        let compared = pivot(expression_of(
            call("polars.element", Vec::new()),
            vec![
                compared_with("Expr.eq", expression_from(null(), &[])),
                cast_to(Representative::Null, Vec::new()),
            ],
        ));
        assert_eq!(
            tables_refuse(
                &compared,
                at(&[parameter("aggregate_function"), Segment::Method(1)]),
                Some(TableStage::Execution),
                "conversion from `bool` to `null` failed in column 'a' for 2 out of 3 values: [true, false]"
            ),
            vec![Limit::AGroupAggregate]
        );
        let divided = pivot(expression_of(
            call("polars.element", Vec::new()),
            vec![
                compared_with("Expr.truediv", expression_from(null(), &[])),
                cast_to(Representative::Null, Vec::new()),
            ],
        ));
        assert_eq!(
            tables_refuse(
                &divided,
                at(&[parameter("aggregate_function"), Segment::Method(1)]),
                Some(TableStage::Execution),
                "conversion from `f64` to `null` failed in column 'a' for 2 out of 3 values: [1.0, 3.0]"
            ),
            vec![Limit::AGroupAggregate]
        );
        // A cast of the values of the group is refused as the tables refuse it.
        let group = pivot(expression_of(
            call("polars.element", Vec::new()),
            vec![cast_to(Representative::UInt16, Vec::new())],
        ));
        assert_eq!(
            tables_refuse(
                &group,
                at(&[parameter("aggregate_function"), Segment::Method(0)]),
                Some(TableStage::Execution),
                "conversion from `str` to `u16` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]"
            ),
            vec![]
        );
        // A table with no rows has no groups. What an aggregate over no rows replaces there is a
        // null, to which a numeric value does not cast.
        let reason =
            "conversion from `i32` to `null` failed in column 'literal' for 1 out of 1 values: [1]";
        assert_eq!(
            polars_refuses(&case, None, Stage::Empty, reason, Vec::new()),
            vec![Limit::AGroupAggregate]
        );
        let select = select(vec![expression_from(column("a"), &["Expr.forward_fill"])]);
        assert_eq!(
            polars_refuses(&select, None, Stage::Empty, reason, Vec::new()),
            vec![]
        );
    }

    #[test]
    fn the_empty_table_of_a_pivot_is_excused_for_a_null_dtype_however_it_is_quoted() {
        let case = pivot(expression_from(column("a"), &["Expr.cum_sum"]));
        for reason in [
            "invalid series dtype: expected `Duration`, got `null` for series with name `a`",
            "expected Date or Datetime, got null",
        ] {
            assert_eq!(
                polars_refuses(&case, None, Stage::Empty, reason, Vec::new()),
                vec![Limit::AGroupAggregate],
                "{reason}"
            );
        }
    }

    // ----- Rules that refuse what Polars allows
    #[test]
    fn a_rule_refusing_an_integer_key_is_excused_by_no_limit_that_does_not_name_it() {
        // `true.first() <= (null != true) > b` and the same from a column: the rule that a join's
        // key is elementwise is refused for what the key holds, which no literal root, null
        // comparison or aggregate in it explains.
        let key = |root: Call| {
            expression_of(
                root,
                vec![
                    call("Expr.first", Vec::new()),
                    compared_with(
                        "Expr.le",
                        expression_of(
                            null(),
                            vec![compared_with("Expr.ne", expression_from(literal(), &[]))],
                        ),
                    ),
                    compared_with("Expr.gt", expression_from(column("b"), &[])),
                ],
            )
        };
        let rule = "key-is-elementwise";
        for root in [literal(), column("f")] {
            let case = join(key(root), expression_from(column("rf"), &[]));
            let location = at(&[parameter("left_on"), Segment::Item(0)]);
            assert_eq!(rule_refuses(&case, location, rule, "a rule"), vec![]);
        }
    }
    /// A join key that is a null literal of `Null` with a running count: Polars allows the key
    /// because it is wholly a scalar, and a column of `Null` as the key is not elementwise.
    const A_KEY_OF_ONE_LITERAL: &str = r#"{"a":"Int16","b":"Datetime(us)","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.join","arguments":{"other":{"table":"other"},"on":{"list":[{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null},"dtype":{"dtype":"Null"}}},"methods":[{"entry":"Expr.cum_count","arguments":{"reverse":{"boolean":true}}}]}}]},"nulls_equal":{"boolean":false},"build_side":{"choice":"prefer_left"}}}}]}"#;

    #[test]
    fn a_case_that_two_limits_explain_is_excused_by_both() {
        // The literal is why Polars allows the key: a column of its dtype is refused as
        // the tables say. So is the key being wholly a scalar, which has a limit of
        // its own, and nothing is gated on the other not applying.
        let case = Case::decode(A_KEY_OF_ONE_LITERAL.as_bytes()).expect("a case");
        assert_eq!(
            excused_by(&case),
            vec![Limit::ALiteral, Limit::AScalarInAKey]
        );
    }

    /// The window that explodes, alone: its groups are fewer than the rows.
    const AN_EXPLODE_ALONE: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.filter","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[{"entry":"Expr.first","arguments":{}},{"entry":"Expr.over","arguments":{"partition_by":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}]},"mapping_strategy":{"choice":"explode"}}}]}}]}}}}]}"#;

    #[test]
    fn a_lengths_refusal_that_remains_without_the_explode_is_the_rows_and_not_the_explode() {
        // Polars refuses `lit(1).over(order_by=null) < 1` as a filter for lengths with
        // no explode in sight; the explode in the second predicate is no cause of it,
        // and the same filter with that window not exploding is refused the same
        // way. Where the refusal goes when the explode does, it is the explode's.
        let case = |text: &str| Case::decode(text.as_bytes()).expect("a case");
        let refused = |case: &Case| {
            std::thread::scope(|scope| {
                std::thread::Builder::new()
                    .stack_size(256 << 20)
                    .spawn_scoped(scope, || {
                        polars_refuses(case, None, Stage::Rows, LENGTHS, Vec::new())
                    })
                    .expect("a thread")
                    .join()
                    .expect("the limits are asked")
            })
        };
        assert_eq!(
            refused(&case(AN_EXPLODE_ALONE)),
            vec![Limit::AnExplodeChangesTheLengths]
        );
    }

    // ----- Options, lengths, overflow, panic: the reason gates what has no location

    fn explode() -> Call {
        over("k", Some("explode"))
    }

    /// The location of the method at index `inner` of the argument `name` of the method at index
    /// `method` of item 0 of `exprs`.
    fn in_operand(method: usize, name: &str, inner: usize) -> Location {
        at(&[
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(method),
            parameter(name),
            Segment::Method(inner),
        ])
    }

    const LENGTHS: &str = "lengths don't match: zip node received non-equal length inputs";

    #[test]
    fn an_explode_excuses_what_the_window_and_what_follows_it_are_given_and_not_what_is_before() {
        // Window at method 1: the call after it, and the arguments of the methods after it, are
        // given its rows.
        let case = select(vec![expression_of(
            column("a"),
            vec![
                call("Expr.cum_sum", Vec::new()),
                explode(),
                compared_with("Expr.eq", expression_from(column("b"), &["Expr.cum_sum"])),
            ],
        )]);
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 2), ROWS, LENGTHS),
            vec![Limit::AnExplodeChangesTheLengths]
        );
        assert_eq!(
            tables_refuse(&case, in_operand(2, "other", 0), ROWS, LENGTHS),
            vec![Limit::AnExplodeChangesTheLengths]
        );
        // Before the window, or in its own arguments, they are not.
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 0), ROWS, LENGTHS),
            vec![]
        );
        assert_eq!(
            tables_refuse(&case, in_operand(1, "partition_by", 0), ROWS, LENGTHS),
            vec![]
        );
        // Another reason is not about the rows an explode changes.
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 2), ROWS, "no"),
            vec![]
        );
    }

    #[test]
    fn an_explode_in_an_unrelated_later_operand_or_item_excuses_nothing() {
        let later = select(vec![expression_of(
            column("a"),
            vec![
                call("Expr.cum_sum", Vec::new()),
                compared_with("Expr.eq", expression_of(column("b"), vec![explode()])),
            ],
        )]);
        assert_eq!(
            tables_refuse(&later, method_location_of("exprs", 0, 0), ROWS, LENGTHS),
            vec![]
        );
        let elsewhere = select(vec![
            expression_from(column("a"), &["Expr.cum_sum"]),
            expression_of(column("b"), vec![explode()]),
        ]);
        assert_eq!(
            tables_refuse(&elsewhere, method_location_of("exprs", 0, 0), ROWS, LENGTHS),
            vec![]
        );
    }

    #[test]
    fn a_refusal_about_lengths_is_the_explodes_or_the_rows_by_whether_there_is_an_explode() {
        let reason = "lengths don't match: zip node received non-equal length inputs";
        let with = select(vec![expression_of(column("a"), vec![explode()])]);
        assert_eq!(
            polars_refuses(&with, None, Stage::Rows, reason, Vec::new()),
            vec![Limit::AnExplodeChangesTheLengths]
        );
        let without = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            polars_refuses(&without, None, Stage::Rows, reason, Vec::new()),
            vec![Limit::TheLengthsOfTheRows]
        );
        // Another reason, or a refusal located at a method, is neither.
        assert_eq!(
            polars_refuses(&without, None, Stage::Rows, "no", Vec::new()),
            vec![]
        );
        assert_eq!(
            polars_refuses(
                &without,
                Some(method_location_of("exprs", 0, 0)),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![]
        );
    }

    #[test]
    fn an_overflow_is_not_a_panic_and_a_panic_is_not_an_overflow() {
        let case = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            polars_refuses(
                &case,
                None,
                Stage::Rows,
                "Polars panicked: attempt to add with overflow",
                Vec::new()
            ),
            vec![Limit::AnOverflow]
        );
        assert_eq!(
            polars_refuses(
                &case,
                None,
                Stage::Rows,
                "Polars panicked: assertion failed: i < self.len()",
                Vec::new()
            ),
            vec![Limit::APanic]
        );
        assert_eq!(
            polars_refuses(&case, None, Stage::Rows, "refused", Vec::new()),
            vec![]
        );
        // The tables recording a panic, where Polars allows the case.
        assert_eq!(
            tables_refuse(
                &case,
                method_location_of("exprs", 0, 0),
                ROWS,
                "Polars panicked: should not fail"
            ),
            vec![Limit::APanic]
        );
    }

    // ----- A negative exponent

    const NEGATIVE_EXPONENT: &str =
        "conversion from `i32` to `u32` failed in column 'literal' for 1 out of 1 values: [-1]";

    /// A literal that is the integer `number`, without an explicit dtype.
    fn integer_literal(number: i64) -> Expression {
        expression_from(
            call("polars.lit", vec![("value", Value::Integer(number))]),
            &[],
        )
    }

    fn pow_of(exponent: Expression) -> Call {
        call("Expr.pow", vec![("exponent", Value::Expression(exponent))])
    }

    #[test]
    fn a_failed_cast_to_a_u32_is_excused_where_a_power_is_given_a_negative_exponent() {
        let case = select(vec![expression_of(
            column("a"),
            vec![pow_of(integer_literal(-1))],
        )]);
        assert_eq!(
            polars_refuses(&case, None, Stage::Rows, NEGATIVE_EXPONENT, Vec::new()),
            vec![Limit::ANegativeExponent]
        );
        // A power in an expression the expression is given reaches it too.
        let nested = select(vec![expression_of(
            column("a"),
            vec![compared_with(
                "Expr.eq",
                expression_of(column("k"), vec![pow_of(integer_literal(-1))]),
            )],
        )]);
        assert_eq!(
            polars_refuses(&nested, None, Stage::Rows, NEGATIVE_EXPONENT, Vec::new()),
            vec![Limit::ANegativeExponent]
        );
    }

    #[test]
    fn a_failed_cast_to_a_u32_is_excused_where_top_k_is_given_a_count_no_index_holds() {
        const BEYOND: &str = "conversion from `i64` to `u32` failed in column 'literal' for 1 out of 1 values: [4294967296]";
        let top_k = |count: i64, method: &str| {
            select(vec![expression_of(
                column("a"),
                vec![call(
                    method,
                    vec![("k", Value::Expression(integer_literal(count)))],
                )],
            )])
        };
        for method in ["Expr.top_k", "Expr.bottom_k"] {
            for count in [4_294_967_296, i64::MAX, -1] {
                let named = format!(
                    "conversion from `i64` to `u32` failed in column 'literal' for 1 out of 1 values: [{count}]"
                );
                assert_eq!(
                    polars_refuses(&top_k(count, method), None, Stage::Rows, &named, Vec::new()),
                    vec![Limit::ACountNoIndexHolds],
                    "{method} {count}"
                );
            }
        }
        // A count an index holds is no such count, so the same refusal is not excused by it.
        for count in [0, 1, 4_294_967_295] {
            assert_eq!(
                polars_refuses(
                    &top_k(count, "Expr.top_k"),
                    None,
                    Stage::Rows,
                    BEYOND,
                    Vec::new()
                ),
                Vec::<Limit>::new(),
                "{count}"
            );
        }
        // A count beyond an index of another call, or one that is no refusal of the rows, is not.
        let head = select(vec![expression_of(
            column("a"),
            vec![call(
                "Expr.head",
                vec![("n", Value::Expression(integer_literal(4_294_967_296)))],
            )],
        )]);
        assert_eq!(
            polars_refuses(&head, None, Stage::Rows, BEYOND, Vec::new()),
            Vec::<Limit>::new()
        );
        assert_eq!(
            polars_refuses(
                &top_k(i64::MAX, "Expr.top_k"),
                None,
                Stage::Schema,
                BEYOND,
                Vec::new()
            ),
            Vec::<Limit>::new()
        );
        assert_eq!(
            excused_by_kept("uncovered-a-count-no-index-holds.case"),
            vec![Limit::ACountNoIndexHolds]
        );
    }

    #[test]
    fn a_count_of_top_k_excuses_only_the_refusal_of_its_own_value() {
        // What Polars 2.2.0 says of a negative count. Of a plain column, it says that the value of
        // `k` is invalid. In a group or after a literal, it says that its cast to `u32` failed.
        const INVALID: &str = "invalid value of 'k' in top_k: Int32(-1)";
        const CAST_FAILED: &str =
            "conversion from `i32` to `u32` failed in column '' for 1 out of 1 values: [-1]";
        const ANOTHER: &str = "conversion from `i64` to `u32` failed in column 'literal' for 1 out of 1 values: [4294967296]";
        let top_k = |count: i64, method: &str| {
            select(vec![expression_of(
                column("a"),
                vec![call(
                    method,
                    vec![("k", Value::Expression(integer_literal(count)))],
                )],
            )])
        };
        for method in ["Expr.top_k", "Expr.bottom_k"] {
            for reason in [INVALID, CAST_FAILED] {
                assert_eq!(
                    polars_refuses(&top_k(-1, method), None, Stage::Rows, reason, Vec::new()),
                    vec![Limit::ACountNoIndexHolds],
                    "{method} {reason}"
                );
            }
            // The refusal of another value than the count, or of another count, is not its own.
            for (count, reason) in [(-1, ANOTHER), (-2, INVALID), (-2, CAST_FAILED)] {
                assert_eq!(
                    polars_refuses(&top_k(count, method), None, Stage::Rows, reason, Vec::new()),
                    Vec::<Limit>::new(),
                    "{method} {count} {reason}"
                );
            }
        }
    }

    #[test]
    fn a_positive_count_does_not_excuse_a_siblings_failed_cast() {
        let top_k = |count| {
            expression_of(
                column("a"),
                vec![call("Expr.top_k", vec![("k", Value::Expression(count))])],
            )
        };
        let counted = top_k(expression_from(
            literal_of(Value::Integer(-1), polars::prelude::DataType::Int32),
            &["Expr.abs"],
        ));
        assert!(observe(&select(vec![counted.clone()])).refusal.is_none());

        // The smallest value of b is 1. Its negation fails to cast to UInt32 with either count.
        let cast = expression_of(
            column("b"),
            vec![
                plain("Expr.min"),
                plain("Expr.neg"),
                cast_to(Representative::UInt32, Vec::new()),
            ],
        );
        let with_cast = |counted| Case {
            argument: Representative::Int32,
            ..select(vec![counted, cast.clone()])
        };
        let case = with_cast(counted);
        let refusal = observe(&case).refusal.expect("the cast refuses -1");
        assert_eq!(refusal.stage, Stage::Rows);
        assert!(refusal.location.is_none());
        assert_eq!(count_named(&refusal.reason), Some(-1));
        assert_eq!(
            observe(&with_cast(top_k(integer_literal(1)))).refusal,
            Some(refusal.clone())
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, &refusal.reason),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn an_oversized_count_that_polars_runs_does_not_excuse_a_siblings_failed_cast() {
        const BEYOND_INDEX: i64 = 4_294_967_296;
        let top_k = |count| {
            expression_of(
                column("a"),
                vec![call(
                    "Expr.top_k",
                    vec![("k", Value::Expression(integer_literal(count)))],
                )],
            )
        };
        // Streaming top_k casts `k` to `usize`, so this count returns all the sample rows.
        assert!(
            observe(&select(vec![top_k(BEYOND_INDEX)]))
                .refusal
                .is_none()
        );

        // The minimum of b is 1, so its sum fails to cast to UInt32 with either count.
        let cast = expression_of(
            column("b"),
            vec![
                plain("Expr.min"),
                compared_with("Expr.add", integer_literal(BEYOND_INDEX - 1)),
                cast_to(Representative::UInt32, Vec::new()),
            ],
        );
        let row_refusal = |case: &Case| {
            let refusal = observe(case).refusal.expect("the cast refuses 2^32");
            assert_eq!(refusal.stage, Stage::Rows);
            assert!(refusal.location.is_none());
            assert!(
                refusal
                    .reason
                    .starts_with("conversion from `i64` to `u32` failed")
            );
            assert!(
                refusal
                    .reason
                    .ends_with("for 1 out of 1 values: [4294967296]")
            );
            refusal
        };
        let case = select(vec![top_k(BEYOND_INDEX), cast.clone()]);
        let refusal = row_refusal(&case);
        row_refusal(&select(vec![top_k(1), cast]));
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, &refusal.reason),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
        assert_eq!(
            refused_with_valid_index_counts(&case, BEYOND_INDEX, &refusal),
            Some(true)
        );
    }

    fn literal_of(value: Value, dtype: polars::prelude::DataType) -> Call {
        call(
            "polars.lit",
            vec![
                ("value", value),
                (
                    "dtype",
                    Value::Dtype(
                        DocumentDtype::new(from_polars_dtype(&dtype), TimeZonePolicy::Validate)
                            .expect("a dtype"),
                    ),
                ),
            ],
        )
    }

    #[test]
    fn a_failed_cast_is_excused_where_a_literal_does_not_cast_to_its_dtype_and_not_where_it_does() {
        use polars::prelude::DataType as D;
        assert_eq!(
            excused_by_kept("uncovered-a-literal-that-does-not-cast.case"),
            vec![Limit::ALiteralThatDoesNotCast]
        );
        let refused = |literal: Call, reason: &str| {
            polars_refuses(
                &select(vec![expression_of(literal, Vec::new())]),
                None,
                Stage::Schema,
                reason,
                Vec::new(),
            )
        };
        let failed_cast =
            "conversion from `i64` to `i8` failed in column 'literal' for 1 out of 1 values: [300]";
        // An integer or a float past the dtype's edge does not cast. A string that does not parse
        // into the dtype does not cast either.
        for literal in [
            literal_of(Value::Integer(300), D::Int8),
            literal_of(Value::Float(300.0), D::Int8),
            literal_of(Value::String("abc".to_owned()), D::Int8),
        ] {
            let said = format!("{:?}", literal.argument("value"));
            assert_eq!(
                refused(literal, failed_cast),
                vec![Limit::ALiteralThatDoesNotCast],
                "{said}"
            );
        }
        assert_eq!(
            refused(
                literal_of(Value::String("1".to_owned()), D::Boolean),
                "casting from Utf8View to Boolean not supported"
            ),
            vec![Limit::ALiteralThatDoesNotCast]
        );
        // A literal that casts is no cause of the failed cast, and a float with a fractional
        // subexpression casts to integers by truncating it.
        for literal in [
            literal_of(Value::Integer(100), D::Int8),
            literal_of(Value::Float(100.0), D::Int8),
            literal_of(Value::Float(1.5), D::Int8),
            literal_of(Value::String("100".to_owned()), D::Int8),
        ] {
            assert_eq!(refused(literal, failed_cast), Vec::<Limit>::new());
        }
        // Nor is one where the refusal is of the rows.
        assert_eq!(
            polars_refuses(
                &select(vec![expression_of(
                    literal_of(Value::Integer(300), D::Int8),
                    Vec::new()
                )]),
                None,
                Stage::Rows,
                failed_cast,
                Vec::new()
            ),
            Vec::<Limit>::new()
        );
    }

    #[test]
    fn a_failed_cast_to_a_u32_is_excused_where_a_power_is_given_an_exponent_that_casts_to_a_negative_integer()
     {
        use polars::prelude::DataType as D;
        let refused = |exponent: Call| {
            let case = select(vec![expression_of(
                column("a"),
                vec![pow_of(expression_of(exponent, Vec::new()))],
            )]);
            polars_refuses(&case, None, Stage::Rows, NEGATIVE_EXPONENT, Vec::new())
        };
        // A string and a float given a dtype are the numeric values that they cast to.
        assert_eq!(
            refused(literal_of(Value::String("-1".to_owned()), D::Int32)),
            vec![Limit::ANegativeExponent]
        );
        assert_eq!(
            refused(literal_of(Value::Float(-2.0), D::Int8)),
            vec![Limit::ANegativeExponent]
        );
        // And one that casts to a value `>= 0` is not negative.
        assert_eq!(
            refused(literal_of(Value::String("1".to_owned()), D::Int32)),
            Vec::<Limit>::new()
        );
    }

    #[test]
    fn a_failed_cast_to_a_u32_is_excused_where_a_power_is_given_an_exponent_past_32_bits() {
        assert_eq!(
            excused_by_kept("uncovered-a-negative-exponent--a-value-past-32-bits.case"),
            vec![Limit::ANegativeExponent]
        );
        let refused = |exponent: i64| {
            let case = select(vec![expression_of(
                column("a"),
                vec![pow_of(integer_literal(exponent))],
            )]);
            polars_refuses(&case, None, Stage::Rows, NEGATIVE_EXPONENT, Vec::new())
        };
        // The largest unsigned 32-bit integer is no failed cast, and the next integer is.
        assert_eq!(
            refused(i64::from(u32::MAX) + 1),
            vec![Limit::ANegativeExponent]
        );
        assert_eq!(refused(i64::from(u32::MAX)), Vec::<Limit>::new());
    }

    #[test]
    fn an_invalid_base_of_to_integer_is_excused_where_the_rows_hold_it_and_not_where_it_is_a_literal()
     {
        assert_eq!(
            excused_by_kept("uncovered-a-base-that-is-no-base.case"),
            vec![Limit::ABaseThatIsNoBase]
        );
        // A base read from a string column is parsed into an integer, which a string may not be.
        assert_eq!(
            excused_by_kept("uncovered-a-base-that-is-no-base--a-text-column.case"),
            vec![Limit::ABaseThatIsNoBase]
        );
        const INVALID_BASE: &str = "`to_integer` called with invalid base";
        let to_integer = |base: Expression| {
            let call = call(
                "Expr.str.to_integer",
                vec![("base", Value::Expression(base))],
            );
            select(vec![expression_of(column("a"), vec![call])])
        };
        let read = to_integer(expression_of(column("k"), Vec::new()));
        assert_eq!(
            polars_refuses(&read, None, Stage::Rows, INVALID_BASE, Vec::new()),
            vec![Limit::ABaseThatIsNoBase]
        );
        let parsed = to_integer(integer_literal(1));
        assert_eq!(
            polars_refuses(&parsed, None, Stage::Rows, INVALID_BASE, Vec::new()),
            Vec::<Limit>::new()
        );
    }

    #[test]
    fn a_base_is_excused_only_where_polars_allows_the_case_with_a_base_of_ten() {
        // The control, asked of Polars. Polars refuses each case of a base read from the rows. It
        // does not refuse the objection once every such base is 10, the base the tables measured.
        // The base is thus the cause, and the parsed string is not. The sample's string does not
        // parse into a numeric dtype.
        for name in [
            "uncovered-a-base-that-is-no-base.case",
            "uncovered-a-base-that-is-no-base--a-text-column.case",
        ] {
            let case = kept_case(name);
            let refusal = observe(&case).refusal.expect("Polars refuses the case");
            assert_eq!(refusal.stage, Stage::Rows, "{name}");
            assert_eq!(
                refused_with_a_base_of_ten(&case, &refusal),
                Some(false),
                "{name}: {}",
                refusal.reason
            );
        }
        // The string of the sample is not numeric, so a strict parse of it with a base of 10 is
        // refused. That refusal is the string's. No base is the cause. It is thus no excuse.
        let to_integer = |base: Expression, strict: bool| {
            call(
                "Expr.str.to_integer",
                vec![
                    ("base", Value::Expression(base)),
                    ("strict", Value::Boolean(Some(strict))),
                ],
            )
        };
        let strict = select(vec![expression_of(
            column("g"),
            vec![to_integer(integer_literal(10), true)],
        )]);
        let refusal = observe(&strict)
            .refusal
            .expect("Polars refuses a strict reading");
        assert!(
            refusal.reason.starts_with("strict integer parsing failed"),
            "{}",
            refusal.reason
        );
        assert_eq!(
            polars_refuses(&strict, None, Stage::Rows, &refusal.reason, Vec::new()),
            Vec::<Limit>::new()
        );
        let strict_words = refusal.reason.clone();
        // Parsed from the string column, with the parse lenient, Polars refuses the base alone, and
        // allows the case with a base of 10.
        let read = select(vec![expression_of(
            column("g"),
            vec![to_integer(expression_from(column("g"), &[]), false)],
        )]);
        let refusal = observe(&read).refusal.expect("Polars refuses the base");
        assert!(
            refusal
                .reason
                .starts_with("conversion from `str` to `u32` failed"),
            "{}",
            refusal.reason
        );
        assert_eq!(excused_by(&read), vec![Limit::ABaseThatIsNoBase]);
        let lenient = select(vec![expression_of(
            column("g"),
            vec![to_integer(integer_literal(10), false)],
        )]);
        assert_eq!(observe(&lenient).refusal, None);
        // The same words from a cast the base has no subexpression in are the cast's, and the
        // control still refuses them where the base is 10: no refusal is excused.
        let elsewhere = select(vec![
            expression_of(
                column("g"),
                vec![to_integer(expression_from(column("g"), &[]), false)],
            ),
            expression_of(
                column("g"),
                vec![cast_to(Representative::UInt32, Vec::new())],
            ),
        ]);
        let refusal = observe(&elsewhere)
            .refusal
            .expect("Polars refuses the base and the cast");
        assert_eq!(refused_with_a_base_of_ten(&elsewhere, &refusal), Some(true));
        assert_eq!(excused_by(&elsewhere), Vec::<Limit>::new());
        // The case where the base is read from a column and another expression parses a string into
        // a 32-bit integer. Polars refuses with the words of that cast whatever the base is, also
        // where it is 10. Thus the cast is the cause, and the limit does not excuse them.
        let cast_elsewhere = select(vec![
            expression_of(
                column("g"),
                vec![to_integer(expression_from(column("g"), &[]), false)],
            ),
            expression_of(
                column("h"),
                vec![cast_to(Representative::UInt32, Vec::new())],
            ),
        ]);
        let words =
            "conversion from `str` to `u32` failed in column 'h' for 1 out of 1 values: [\"x\"]";
        assert_eq!(
            polars_refuses(&cast_elsewhere, None, Stage::Rows, words, Vec::new()),
            Vec::<Limit>::new()
        );
        // Asked as one refusal with no location, which the limit reads, against the tables' own
        // prediction: the control alone keeps the words of a strict parse of the string from being
        // excused where a base reads a column, for with a base of 10 Polars refuses the same words.
        let strict_base = select(vec![expression_of(
            column("g"),
            vec![to_integer(expression_from(column("g"), &[]), true)],
        )]);
        let prediction = predict(&strict_base);
        assert_eq!(prediction.verdict, Verdict::Allows, "the tables allow it");
        let observed = Observed {
            refusal: Some(Refusal {
                stage: Stage::Rows,
                at: String::new(),
                location: None,
                reason: strict_words,
            }),
            expressions: Vec::new(),
            ..Observed::default()
        };
        assert_eq!(
            refused_with_a_base_of_ten(&strict_base, observed.refusal.as_ref().expect("a refusal")),
            Some(true)
        );
        assert_eq!(
            excuses(&strict_base, &prediction, &observed),
            Vec::<Limit>::new()
        );
    }

    #[test]
    fn a_failed_cast_to_a_u32_is_excused_where_a_power_is_given_a_negative_value() {
        // A subtraction, a negation, a flip of the bits, a difference and a negative integer
        // literal make the values of a column negative.
        assert_eq!(
            excused_by_kept("uncovered-a-negative-exponent--a-difference.case"),
            vec![Limit::ANegativeExponent]
        );
        for exponent in [
            expression_of(
                column("b"),
                vec![compared_with("Expr.sub", expression_from(column("k"), &[]))],
            ),
            expression_from(column("k"), &["Expr.neg"]),
            expression_from(column("k"), &["Expr.not_"]),
            expression_from(column("k"), &["Expr.diff"]),
            expression_of(
                column("k"),
                vec![compared_with("Expr.add", integer_literal(-3))],
            ),
            expression_of(
                column("k"),
                vec![compared_with("Expr.mul", integer_literal(-1))],
            ),
        ] {
            let case = select(vec![expression_of(column("a"), vec![pow_of(exponent)])]);
            assert_eq!(
                polars_refuses(&case, None, Stage::Rows, NEGATIVE_EXPONENT, Vec::new()),
                vec![Limit::ANegativeExponent]
            );
        }
    }

    #[test]
    fn a_failed_cast_to_a_u32_is_not_excused_by_a_sum_or_a_product_of_columns() {
        // The sample's rows are 1, a null and 3. A sum or a product of columns and positive numeric
        // literals is thus never negative. Something else made the value fail to cast.
        for exponent in [
            expression_of(
                column("k"),
                vec![compared_with("Expr.add", expression_from(column("a"), &[]))],
            ),
            expression_of(
                column("k"),
                vec![compared_with("Expr.mul", expression_from(column("a"), &[]))],
            ),
            expression_of(
                column("k"),
                vec![compared_with("Expr.add", integer_literal(3))],
            ),
        ] {
            let case = select(vec![expression_of(column("a"), vec![pow_of(exponent)])]);
            assert_eq!(
                polars_refuses(&case, None, Stage::Rows, NEGATIVE_EXPONENT, Vec::new()),
                vec![]
            );
        }
    }

    #[test]
    fn a_failed_cast_to_a_u32_is_not_excused_without_a_power_with_a_negative_exponent() {
        // A power with a positive or a column exponent is not why a value fails to cast to `u32`.
        // Neither is a negative value given to another call.
        for case in [
            select(vec![expression_of(
                column("a"),
                vec![pow_of(integer_literal(2))],
            )]),
            select(vec![expression_of(
                column("a"),
                vec![pow_of(expression_from(column("b"), &[]))],
            )]),
            select(vec![expression_of(
                column("a"),
                vec![compared_with("Expr.sub", integer_literal(-1))],
            )]),
        ] {
            assert_eq!(
                polars_refuses(&case, None, Stage::Rows, NEGATIVE_EXPONENT, Vec::new()),
                vec![]
            );
        }
    }

    #[test]
    fn only_a_failed_cast_to_a_u32_of_the_rows_without_a_location_is_excused_for_a_power() {
        let case = select(vec![expression_of(
            column("a"),
            vec![pow_of(integer_literal(-1))],
        )]);
        for reason in [
            "conversion from `i32` to `u8` failed in column 'literal' for 1 out of 1 values: [-1]",
            "`pow` operation not supported for dtype `str` as base",
        ] {
            assert_eq!(
                polars_refuses(&case, None, Stage::Rows, reason, Vec::new()),
                vec![],
                "{reason}"
            );
        }
        // A refusal that Polars locates at a call is the call's.
        assert_eq!(
            polars_refuses(
                &case,
                Some(method_location_of("exprs", 0, 0)),
                Stage::Rows,
                NEGATIVE_EXPONENT,
                Vec::new()
            ),
            vec![]
        );
        assert_eq!(
            polars_refuses(&case, None, Stage::Schema, NEGATIVE_EXPONENT, Vec::new()),
            vec![]
        );
    }

    // ----- A bound the dtype cannot hold

    const BOUND_NOT_HELD: &str =
        "conversion from `f64` to `i8` failed in column 'b' for 1 out of 1 values: [NaN]";

    fn clip_with(lower: Option<Expression>, upper: Option<Expression>) -> Call {
        let mut given = Vec::new();
        if let Some(lower) = lower {
            given.push(("lower_bound", Value::Expression(lower)));
        }
        if let Some(upper) = upper {
            given.push(("upper_bound", Value::Expression(upper)));
        }
        call("Expr.clip", given)
    }

    /// What the limits make of a refusal that Polars gives `case`, asked on a stack that Polars'
    /// query plans fit on: the limit runs Polars again.
    fn refused_for_a_bound(
        case: &Case,
        location: Option<Location>,
        stage: Stage,
        reason: &str,
    ) -> Vec<Limit> {
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(scope, || {
                    polars_refuses(case, location, stage, reason, Vec::new())
                })
                .expect("a thread")
                .join()
                .expect("the limits are asked")
        })
    }

    #[test]
    fn a_failed_cast_is_excused_where_a_bound_of_a_clip_is_why() {
        // A bound given to a clip, whatever it holds, a root or a method, is the cause where
        // Polars stops refusing for a failed cast once the clip has none.
        for clip in [
            clip_with(Some(expression_from(column("b"), &["Expr.sqrt"])), None),
            clip_with(None, Some(integer_literal(300))),
            clip_with(
                Some(integer_literal(-1)),
                Some(expression_from(column("k"), &["Expr.log1p"])),
            ),
        ] {
            let case = select(vec![expression_of(column("a"), vec![clip])]);
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Rows, BOUND_NOT_HELD),
                vec![Limit::ABoundTheDtypeCannotHold]
            );
        }
        // A clip inside what another call is given is the same.
        let nested = select(vec![expression_of(
            column("a"),
            vec![compared_with(
                "Expr.eq",
                expression_of(
                    column("k"),
                    vec![clip_with(Some(integer_literal(-1)), None)],
                ),
            )],
        )]);
        assert_eq!(
            refused_for_a_bound(&nested, None, Stage::Rows, BOUND_NOT_HELD),
            vec![Limit::ABoundTheDtypeCannotHold]
        );
    }

    #[test]
    fn a_failed_cast_is_excused_in_the_empty_table_where_an_aggregate_is_a_bound() {
        // `lit(1, Datetime).clip(lower_bound=k.entropy())`: the entropy of no rows is a NaN, a
        // value of its own that the bound is cast to the dtype from, where a column of no rows has
        // none to cast.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-bound-the-dtype-cannot-hold--an-aggregate-in-the-empty-table.case"
            ),
            vec![Limit::ABoundTheDtypeCannotHold]
        );
        let held = "conversion from `f64` to `datetime[μs, UTC]` failed in column 'k' for 1 out of 1 values: [NaN]";
        let case = select(vec![expression_of(
            column("a"),
            vec![clip_with(
                Some(expression_from(column("k"), &["Expr.entropy"])),
                None,
            )],
        )]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Empty, held),
            vec![Limit::ABoundTheDtypeCannotHold]
        );
        // A clip with no bound is no cause of a failed cast.
        let unbounded = select(vec![expression_of(
            column("a"),
            vec![clip_with(None, None)],
        )]);
        assert_eq!(
            refused_for_a_bound(&unbounded, None, Stage::Empty, held),
            vec![]
        );
    }

    #[test]
    fn a_failed_cast_that_remains_without_the_bounds_is_not_a_bounds() {
        // A negative exponent fails to become a `u32` whether or not a clip has a bound, so the
        // bound is no cause, and the power's limit excuses it alone.
        let case = select(vec![expression_of(
            column("a"),
            vec![
                clip_with(Some(integer_literal(1)), None),
                pow_of(integer_literal(-1)),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, NEGATIVE_EXPONENT),
            vec![Limit::ANegativeExponent]
        );
    }

    #[test]
    fn a_failed_cast_is_not_excused_by_a_bound_without_a_clip_or_without_a_bound_given() {
        let nothing = [
            // No clip at all, and a value that fails to cast elsewhere.
            select(vec![expression_of(
                column("a"),
                vec![compared_with(
                    "Expr.sub",
                    expression_from(column("b"), &["Expr.sqrt"]),
                )],
            )]),
            // A clip with no bound is the expression it follows.
            select(vec![expression_of(
                column("a"),
                vec![clip_with(None, None)],
            )]),
        ];
        for case in nothing {
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Rows, BOUND_NOT_HELD),
                vec![]
            );
        }
    }

    #[test]
    fn only_a_failed_cast_of_the_rows_without_a_location_is_excused_for_a_bound() {
        let case = select(vec![expression_of(
            column("a"),
            vec![clip_with(
                Some(expression_from(column("b"), &["Expr.sqrt"])),
                None,
            )],
        )]);
        for reason in [
            "`clip` operation not supported for dtype `str` (expected: numeric or temporal)",
            "cannot compare string with numeric type (i64)",
        ] {
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Rows, reason),
                vec![],
                "{reason}"
            );
        }
        // A refusal that Polars locates at a call is the call's, and a table with no rows holds no
        // value to cast.
        assert_eq!(
            refused_for_a_bound(
                &case,
                Some(method_location_of("exprs", 0, 0)),
                Stage::Rows,
                BOUND_NOT_HELD
            ),
            vec![]
        );
        for stage in [Stage::Schema, Stage::Empty] {
            assert_eq!(
                refused_for_a_bound(&case, None, stage, BOUND_NOT_HELD),
                vec![]
            );
        }
    }

    // ----- A bound with values of its own

    const STRING_CAST: &str = "conversion from `str` to `i8` failed in column 'b' for 2 out of 3 values: [\"1d\", \"2d\"]";
    const LIST_CAST: &str = "cannot cast List type (inner: 'Int64', to: 'Date')";

    #[test]
    fn a_failed_cast_at_a_clip_is_excused_where_a_bound_is_no_bare_column() {
        let at_the_clip = method_location_of("exprs", 0, 0);
        for bound in [
            integer_literal(1),
            expression_from(null(), &[]),
            expression_from(column("k"), &["Expr.sqrt"]),
        ] {
            let case = select(vec![expression_of(
                column("a"),
                vec![clip_with(Some(bound), None)],
            )]);
            for reason in [STRING_CAST, LIST_CAST] {
                assert_eq!(
                    tables_refuse(&case, at_the_clip.clone(), ROWS, reason),
                    vec![Limit::ABoundWithValuesOfItsOwn],
                    "{reason}"
                );
            }
        }
        // The other bound is the one with values of its own, and a pivot's aggregate is the same.
        let upper = expression_of(
            column("a"),
            vec![clip_with(
                Some(expression_from(column("b"), &[])),
                Some(integer_literal(1)),
            )],
        );
        assert_eq!(
            tables_refuse(
                &select(vec![upper.clone()]),
                at_the_clip.clone(),
                ROWS,
                STRING_CAST
            ),
            vec![Limit::ABoundWithValuesOfItsOwn]
        );
        assert_eq!(
            tables_refuse(
                &pivot(upper),
                at(&[parameter("aggregate_function"), Segment::Method(0)]),
                ROWS,
                STRING_CAST
            ),
            vec![Limit::ABoundWithValuesOfItsOwn]
        );
    }

    #[test]
    fn a_failed_cast_at_a_clip_is_not_excused_by_a_computed_bound_beside_a_bare_one_the_tables_refuse()
     {
        // Beside a bound of `lit(1)`, the bare string column `b` is refused by the tables for the
        // sample's duration strings, as Polars refuses it: the refusal is the bare bound's, and the
        // computed one is no cause. Where `b` is numeric the tables allow it, and the computed
        // bound is why.
        let at_the_clip = method_location_of("exprs", 0, 0);
        let mixed = select(vec![expression_of(
            column("a"),
            vec![clip_with(
                Some(expression_from(column("b"), &[])),
                Some(integer_literal(1)),
            )],
        )]);
        let mut string_case = mixed.clone();
        string_case.argument = Representative::String;
        assert_eq!(
            tables_refuse(&string_case, at_the_clip.clone(), ROWS, STRING_CAST),
            vec![]
        );
        assert_eq!(
            tables_refuse(&mixed, at_the_clip, ROWS, STRING_CAST),
            vec![Limit::ABoundWithValuesOfItsOwn]
        );
    }

    #[test]
    fn a_failed_cast_at_a_clip_is_not_excused_by_a_bound_that_is_a_bare_column_or_absent() {
        // A bare column holds the sample's rows as the tables measured them, and Polars refuses
        // it the same way; a clip with no bound casts nothing.
        let at_the_clip = method_location_of("exprs", 0, 0);
        for clip in [
            clip_with(
                Some(expression_from(column("b"), &[])),
                Some(expression_from(column("k"), &[])),
            ),
            clip_with(None, None),
        ] {
            let case = select(vec![expression_of(column("a"), vec![clip])]);
            assert_eq!(
                tables_refuse(&case, at_the_clip.clone(), ROWS, STRING_CAST),
                vec![]
            );
        }
    }

    #[test]
    fn only_a_failed_cast_of_the_rows_at_the_clip_itself_is_excused_for_a_bound_of_its_own() {
        let case = select(vec![expression_of(
            column("a"),
            vec![
                clip_with(Some(integer_literal(1)), None),
                compared_with("Expr.sub", integer_literal(1)),
            ],
        )]);
        // Another reason, another stage, and another call of the expression.
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 0), ROWS, "no"),
            vec![]
        );
        assert_eq!(
            tables_refuse(
                &case,
                method_location_of("exprs", 0, 0),
                Some(TableStage::SchemaResolution),
                STRING_CAST
            ),
            vec![]
        );
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 1), ROWS, STRING_CAST),
            vec![]
        );
    }

    const STRING_COUNT: &str = "conversion from `str` to `u64` failed in column 'b' for 2 out of 3 values: [\"1d\", \"2d\"]";

    #[test]
    fn a_failed_cast_at_a_count_of_characters_is_excused_where_a_count_is_no_bare_column() {
        // Polars casts a count to an integer, and a string that parses into one is cast. The tables
        // measured the strings of the sample's rows, a duration that does not parse into a numeric
        // dtype.
        let at_the_call = method_location_of("exprs", 0, 0);
        for count in [
            integer_literal(1),
            expression_from(null(), &[]),
            expression_from(column("k"), &["Expr.sqrt"]),
        ] {
            for (id, parameter) in [
                ("Expr.str.pad_end", "length"),
                ("Expr.str.zfill", "length"),
                ("Expr.str.head", "n"),
                ("Expr.str.slice", "offset"),
            ] {
                let counted = call(id, vec![(parameter, Value::Expression(count.clone()))]);
                let case = select(vec![expression_of(column("g"), vec![counted])]);
                assert_eq!(
                    tables_refuse(&case, at_the_call.clone(), ROWS, STRING_COUNT),
                    vec![Limit::ABoundWithValuesOfItsOwn],
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn a_failed_cast_at_a_count_is_not_excused_by_a_bare_column_or_another_call() {
        // A bare column holds the sample's rows as the tables measured them, and Polars refuses it
        // the same way.
        let at_the_call = method_location_of("exprs", 0, 0);
        let bare = call(
            "Expr.str.pad_end",
            vec![(
                "length",
                Value::Expression(expression_from(column("b"), &[])),
            )],
        );
        let case = select(vec![expression_of(column("g"), vec![bare])]);
        assert_eq!(
            tables_refuse(&case, at_the_call.clone(), ROWS, STRING_COUNT),
            vec![]
        );
        // A `str` method given no count casts nothing, and a refusal of another call is not the
        // count's.
        let counted = call(
            "Expr.str.pad_end",
            vec![("length", Value::Expression(integer_literal(1)))],
        );
        let case = select(vec![expression_of(
            column("g"),
            vec![counted, call("Expr.str.to_uppercase", Vec::new())],
        )]);
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 1), ROWS, STRING_COUNT),
            vec![]
        );
        let plain = select(vec![expression_of(
            column("g"),
            vec![call("Expr.str.to_uppercase", Vec::new())],
        )]);
        assert_eq!(
            tables_refuse(&plain, at_the_call, ROWS, STRING_COUNT),
            vec![]
        );
    }

    // ----- A negated bitwise call

    const NOT_OF_A_NULL: &str = "dtype Null not supported in 'not' operation";

    fn and_of(operand: Expression) -> Call {
        call("Expr.and_", vec![("others", many(vec![operand]))])
    }

    /// A null of the dtype Null, which is given as a dtype.
    fn null_literal_with_dtype() -> Call {
        let dtype = DocumentDtype::new(
            Representative::Null.example_dtype(),
            TimeZonePolicy::Validate,
        )
        .expect("a dtype");
        call(
            "polars.lit",
            vec![
                ("value", Value::Boolean(None)),
                ("dtype", Value::Dtype(dtype)),
            ],
        )
    }

    fn truth() -> Call {
        call("polars.lit", vec![("value", Value::Boolean(Some(true)))])
    }

    fn or_of(operand: Expression) -> Call {
        call("Expr.or_", vec![("others", many(vec![operand]))])
    }

    fn xor_of(operand: Expression) -> Call {
        call("Expr.xor", vec![("other", Value::Expression(operand))])
    }

    fn null_plus_null() -> Expression {
        expression_of(
            null(),
            vec![compared_with("Expr.add", expression_from(null(), &[]))],
        )
    }

    fn not() -> Call {
        call("Expr.not_", Vec::new())
    }

    #[test]
    fn a_not_of_the_dtype_null_is_excused_whatever_gives_the_null_its_dtype() {
        for expression in [
            // A null given the dtype Null, which the tables give a literal with none.
            expression_of(
                null_literal_with_dtype(),
                vec![
                    or_of(expression_from(column("f"), &[])),
                    not(),
                    call("Expr.sum", vec![]),
                ],
            ),
            // A null that a call gives the dtype, as the receiver.
            expression_of(
                null(),
                vec![
                    call("Expr.max", Vec::new()),
                    and_of(expression_from(column("f"), &[])),
                    not(),
                ],
            ),
            // As an operand, given by a call and by a literal that has the dtype.
            expression_of(column("f"), vec![and_of(null_plus_null()), not()]),
            expression_of(
                column("f"),
                vec![
                    or_of(expression_from(null_literal_with_dtype(), &[])),
                    not(),
                    call("Expr.min", vec![]),
                ],
            ),
        ] {
            let case = select(vec![expression]);
            assert_eq!(
                polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, NOT_OF_A_NULL),
                vec![Limit::ABitwiseCallOnANull],
                "{}",
                case.document.write()
            );
        }
    }

    #[test]
    fn a_not_of_the_dtype_null_is_not_excused_where_the_tables_give_the_bitwise_call_no_null() {
        for expression in [
            // A null in an operand whose own dtype is a `Boolean`.
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(null(), &["Expr.is_null"])),
                    not(),
                    call("Expr.min", vec![]),
                ],
            ),
            // A null operand of a comparison, before a conjunction of columns.
            expression_of(
                column("f"),
                vec![
                    compared_with("Expr.eq", expression_from(null_literal_with_dtype(), &[])),
                    and_of(expression_from(column("f"), &[])),
                    not(),
                ],
            ),
        ] {
            let case = select(vec![expression]);
            assert_eq!(
                polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, NOT_OF_A_NULL),
                vec![],
                "{}",
                case.document.write()
            );
        }
    }

    #[test]
    fn a_not_after_a_run_of_and_and_or_is_excused_where_any_call_of_the_run_has_a_null_operand() {
        // In `f & a & true` then `not`, with `a` a null, the null is an operand of the first
        // method. It stays in what the run combines. The negation reaches that combination
        // through the calls after the first.
        let and_then_and = |first: Call, second: Call| {
            expression_of(
                column("f"),
                vec![first, second, not(), call("Expr.min", vec![])],
            )
        };
        for expression in [
            and_then_and(
                and_of(expression_from(null_literal_with_dtype(), &[])),
                and_of(expression_from(truth(), &[])),
            ),
            and_then_and(
                and_of(expression_from(null_literal_with_dtype(), &[])),
                or_of(expression_from(truth(), &[])),
            ),
            and_then_and(
                or_of(expression_from(null_literal_with_dtype(), &[])),
                and_of(expression_from(truth(), &[])),
            ),
            and_then_and(
                and_of(expression_from(truth(), &[])),
                or_of(expression_from(null_literal_with_dtype(), &[])),
            ),
            // A null that a call gives the dtype, and a null that is the root of the expression.
            and_then_and(
                and_of(null_plus_null()),
                or_of(expression_from(truth(), &[])),
            ),
            expression_of(
                null_literal_with_dtype(),
                vec![
                    and_of(expression_from(truth(), &[])),
                    and_of(expression_from(truth(), &[])),
                    not(),
                    call("Expr.min", vec![]),
                ],
            ),
        ] {
            let case = select(vec![expression]);
            assert_eq!(
                polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, NOT_OF_A_NULL),
                vec![Limit::ABitwiseCallOnANull],
                "{}",
                case.document.write()
            );
        }
    }

    #[test]
    fn a_not_after_bitwise_calls_with_no_null_operand_or_a_run_that_a_call_breaks_is_not_excused() {
        for expression in [
            // No null at all.
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(truth(), &[])),
                    or_of(expression_from(truth(), &[])),
                    not(),
                ],
            ),
            // The null is in an operand whose own dtype is a `Boolean`.
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(null(), &["Expr.is_null"])),
                    and_of(expression_from(truth(), &[])),
                    not(),
                ],
            ),
            // A call that is no `and` or `or` between the null and the negation ends the run.
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(null_literal_with_dtype(), &[])),
                    call("Expr.is_null", Vec::new()),
                    and_of(expression_from(truth(), &[])),
                    not(),
                ],
            ),
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(null_literal_with_dtype(), &[])),
                    xor_of(expression_from(truth(), &[])),
                    and_of(expression_from(truth(), &[])),
                    not(),
                ],
            ),
            // An `xor` is not what the negation is pushed through.
            expression_of(
                column("f"),
                vec![
                    xor_of(expression_from(null_literal_with_dtype(), &[])),
                    not(),
                ],
            ),
        ] {
            let case = select(vec![expression]);
            assert_eq!(
                polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, NOT_OF_A_NULL),
                vec![],
                "{}",
                case.document.write()
            );
        }
    }

    fn filtered(predicate: Expression) -> Case {
        case_of(call(
            "LazyFrame.filter",
            vec![("predicates", many(vec![predicate]))],
        ))
    }

    const NULL_PREDICATE: &str = "filter predicate must be of type `Boolean`, got `Null`";

    #[test]
    fn a_filter_predicate_that_ends_in_a_bitwise_call_with_a_null_operand_of_any_origin_is_excused()
    {
        for predicate in [
            // A null given the dtype Null, as the root, and as the operand.
            expression_of(
                null_literal_with_dtype(),
                vec![and_of(expression_from(truth(), &[]))],
            ),
            expression_of(
                column("f"),
                vec![and_of(expression_from(null_literal_with_dtype(), &[]))],
            ),
            // A null that a call gives the dtype, before the `and` and in it.
            expression_of(
                null(),
                vec![
                    compared_with("Expr.add", expression_from(null(), &[])),
                    and_of(expression_from(column("f"), &[])),
                ],
            ),
            expression_of(column("f"), vec![and_of(null_plus_null())]),
            // The dtype Null goes on through the `and` and through an `or` of another null.
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(null(), &[])),
                    and_of(expression_from(column("f"), &[])),
                ],
            ),
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(null(), &[])),
                    or_of(expression_from(null(), &[])),
                ],
            ),
        ] {
            let case = filtered(predicate);
            assert_eq!(
                polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, NULL_PREDICATE),
                vec![Limit::ABitwiseCallOnANull],
                "{}",
                case.document.write()
            );
        }
    }

    #[test]
    fn a_filter_predicate_that_polars_gives_a_boolean_is_not_excused_for_the_dtype_null() {
        for predicate in [
            // An `or` or an `xor` of a `Boolean` and a null is a `Boolean`.
            expression_of(column("f"), vec![or_of(expression_from(null(), &[]))]),
            expression_of(null(), vec![or_of(expression_from(column("f"), &[]))]),
            expression_of(column("f"), vec![xor_of(expression_from(null(), &[]))]),
            // A call after the `and` gives what the tables say.
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(null(), &[])),
                    call("Expr.is_null", Vec::new()),
                ],
            ),
            // An `xor` of what an `and` of a null gave is no null.
            expression_of(
                column("f"),
                vec![
                    and_of(expression_from(null(), &[])),
                    xor_of(expression_from(column("f"), &[])),
                ],
            ),
            // The `and` is inside another call, whose result is what the predicate is.
            expression_of(
                column("f"),
                vec![compared_with(
                    "Expr.eq",
                    expression_of(column("f"), vec![and_of(expression_from(null(), &[]))]),
                )],
            ),
        ] {
            let case = filtered(predicate);
            assert_eq!(
                polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, NULL_PREDICATE),
                vec![],
                "{}",
                case.document.write()
            );
        }
    }

    #[test]
    fn a_not_of_the_dtype_null_is_excused_where_a_not_comes_straight_after_an_and_or_an_or() {
        for combined in [
            and_of(expression_from(column("f"), &[])),
            call(
                "Expr.or_",
                vec![("others", many(vec![expression_from(column("f"), &[])]))],
            ),
        ] {
            let case = select(vec![expression_of(
                null(),
                vec![
                    combined,
                    call("Expr.not_", Vec::new()),
                    call("Expr.min", Vec::new()),
                ],
            )]);
            assert_eq!(
                polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, NOT_OF_A_NULL),
                vec![Limit::ABitwiseCallOnANull]
            );
        }
        // In an expression the expression is given too.
        let nested = select(vec![expression_of(
            column("a"),
            vec![compared_with(
                "Expr.eq",
                expression_of(
                    null(),
                    vec![
                        and_of(expression_from(column("f"), &[])),
                        call("Expr.not_", Vec::new()),
                    ],
                ),
            )],
        )]);
        assert_eq!(
            polars_refuses_what_the_tables_allow(&nested, None, Stage::Rows, NOT_OF_A_NULL),
            vec![Limit::ABitwiseCallOnANull]
        );
    }

    #[test]
    fn a_not_of_the_dtype_null_is_not_excused_without_a_not_straight_after_a_bitwise_call() {
        for case in [
            // A not, and no bitwise call.
            select(vec![expression_from(column("f"), &["Expr.not_"])]),
            // A bitwise call that no not follows.
            select(vec![expression_of(
                null(),
                vec![
                    and_of(expression_from(column("f"), &[])),
                    call("Expr.min", Vec::new()),
                ],
            )]),
            // A call between the two.
            select(vec![expression_of(
                null(),
                vec![
                    and_of(expression_from(column("f"), &[])),
                    call("Expr.cum_max", vec![]),
                    call("Expr.not_", Vec::new()),
                ],
            )]),
        ] {
            assert_eq!(
                polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, NOT_OF_A_NULL),
                vec![]
            );
        }
    }

    #[test]
    fn a_bitwise_call_with_no_null_operand_excuses_neither_a_not_nor_a_filter_predicate_of_the_dtype_null()
     {
        // A conjunction of two columns, in a filter or before a not, is not what gave the dtype
        // Null: no null reaches it.
        let predicate = "filter predicate must be of type `Boolean`, got `Null`";
        let filtered = |predicates: Vec<Expression>| {
            case_of(call(
                "LazyFrame.filter",
                vec![("predicates", many(predicates))],
            ))
        };
        let columns =
            || expression_of(column("f"), vec![and_of(expression_from(column("f"), &[]))]);
        assert_eq!(
            polars_refuses_what_the_tables_allow(
                &filtered(vec![columns()]),
                None,
                Stage::Rows,
                predicate
            ),
            vec![]
        );
        // A null in another predicate, which is an operand of no bitwise call, is no cause either.
        assert_eq!(
            polars_refuses_what_the_tables_allow(
                &filtered(vec![expression_from(null(), &["Expr.is_null"]), columns()]),
                None,
                Stage::Rows,
                predicate
            ),
            vec![]
        );
        let negated = select(vec![expression_of(
            column("f"),
            vec![
                and_of(expression_from(column("f"), &[])),
                call("Expr.not_", Vec::new()),
            ],
        )]);
        assert_eq!(
            polars_refuses_what_the_tables_allow(&negated, None, Stage::Rows, NOT_OF_A_NULL),
            vec![]
        );
    }

    #[test]
    fn only_a_refusal_of_a_not_of_the_dtype_null_at_the_rows_with_no_location_is_excused_for_a_not()
    {
        let case = select(vec![expression_of(
            null(),
            vec![
                and_of(expression_from(column("f"), &[])),
                call("Expr.not_", Vec::new()),
            ],
        )]);
        assert_eq!(
            polars_refuses_what_the_tables_allow(
                &case,
                None,
                Stage::Rows,
                "dtype Int8 not supported in 'not' operation"
            ),
            vec![]
        );
        assert_eq!(
            polars_refuses_what_the_tables_allow(
                &case,
                Some(method_location_of("exprs", 0, 1)),
                Stage::Rows,
                NOT_OF_A_NULL
            ),
            vec![]
        );
        assert_eq!(
            polars_refuses_what_the_tables_allow(&case, None, Stage::Schema, NOT_OF_A_NULL),
            vec![]
        );
    }

    #[test]
    fn a_filter_predicate_of_the_dtype_null_is_excused_where_a_bitwise_call_is_in_the_case() {
        // Polars gives `null & f` as a filter's predicate the dtype Null, where select shows a
        // `Boolean`.
        let reason = "filter predicate must be of type `Boolean`, got `Null`";
        let filtered = |predicate: Expression| {
            case_of(call(
                "LazyFrame.filter",
                vec![("predicates", many(vec![predicate]))],
            ))
        };
        let case = filtered(expression_of(
            null(),
            vec![and_of(expression_from(column("f"), &[]))],
        ));
        assert_eq!(
            polars_refuses_what_the_tables_allow(&case, None, Stage::Rows, reason),
            vec![Limit::ABitwiseCallOnANull]
        );
        let other_side = filtered(expression_of(
            column("f"),
            vec![and_of(expression_from(null(), &[]))],
        ));
        assert_eq!(
            polars_refuses_what_the_tables_allow(&other_side, None, Stage::Rows, reason),
            vec![Limit::ABitwiseCallOnANull]
        );
        // A predicate that holds no bitwise call, and another step, are not why.
        let plain = filtered(expression_from(null(), &["Expr.is_null"]));
        assert_eq!(
            polars_refuses_what_the_tables_allow(&plain, None, Stage::Rows, reason),
            vec![]
        );
        let selected = select(vec![expression_of(
            null(),
            vec![and_of(expression_from(column("f"), &[]))],
        )]);
        assert_eq!(
            polars_refuses_what_the_tables_allow(&selected, None, Stage::Rows, reason),
            vec![]
        );
        // Only the refusal of a predicate of the dtype Null, at execution, without a location.
        assert_eq!(
            polars_refuses_what_the_tables_allow(
                &case,
                None,
                Stage::Rows,
                "filter predicate must be of type `Boolean`, got `Int64`"
            ),
            vec![]
        );
        assert_eq!(
            polars_refuses_what_the_tables_allow(&case, None, Stage::Schema, reason),
            vec![]
        );
    }

    // ----- A bitwise call in a join's key

    const A_BITWISE_OBJECTION: &str = "^ on Int64 and Boolean is not supported Hint: cast the Boolean to Int64 using pl.Expr.cast().";

    fn right_key_method_location() -> Location {
        at(&[parameter("right_on"), Segment::Item(0), Segment::Method(0)])
    }

    /// `join(left_on=[k], right_on=[<right>])`, which the tables refuse at the first method of the
    /// right key with `reason`, and Polars allows.
    fn refused_in_a_right_key(right: Expression, reason: &str) -> Vec<Limit> {
        let case = join(expression_from(column("k"), &[]), right);
        excused_by_the_tables_refusing(&case, right_key_method_location(), reason)
    }

    fn excused_by_the_tables_refusing(case: &Case, location: Location, reason: &str) -> Vec<Limit> {
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(scope, || {
                    tables_refuse(case, location, Some(TableStage::SchemaResolution), reason)
                })
                .expect("a thread")
                .join()
                .expect("the limits are asked")
        })
    }

    #[test]
    fn a_bitwise_call_in_a_join_key_is_excused_where_polars_refuses_the_key_when_it_is_selected() {
        // `rb ^ rf` of an integer and a `Boolean`: Polars refuses it as a select item, and the join
        // accepts it.
        assert_eq!(
            refused_in_a_right_key(
                expression_of(
                    column("rb"),
                    vec![compared_with(
                        "Expr.xor",
                        expression_from(column("rf"), &[])
                    )],
                ),
                A_BITWISE_OBJECTION
            ),
            vec![Limit::ABitwiseCallInAJoinKey]
        );
        assert_eq!(
            excused_by_kept("uncovered-a-bitwise-call-in-a-join-key.case"),
            vec![Limit::ABitwiseCallInAJoinKey]
        );
    }

    #[test]
    fn a_bitwise_call_in_a_join_key_excuses_nothing_that_is_not_one_polars_refuses_in_select() {
        let xor = |left: &str, right: &str| {
            expression_of(
                column(left),
                vec![compared_with(
                    "Expr.xor",
                    expression_from(column(right), &[]),
                )],
            )
        };
        // A call that select accepts, so the position is not why Polars allows it.
        assert_eq!(
            refused_in_a_right_key(xor("rk", "rk"), "^ not allowed on i64 and i64"),
            vec![]
        );
        // A refusal that is not about a bitwise call's dtypes.
        assert_eq!(refused_in_a_right_key(xor("rb", "rf"), "no"), vec![]);
        // A call that is not a bitwise one, whatever the reason says.
        assert_eq!(
            refused_in_a_right_key(
                expression_of(
                    column("rb"),
                    vec![compared_with(
                        "Expr.add",
                        expression_from(column("rf"), &[])
                    )],
                ),
                A_BITWISE_OBJECTION
            ),
            vec![]
        );
        // A call that select accepts, with another bitwise call that it refuses in what the call
        // is given: the refusal of the tables is of the outer call, whose dtypes select accepts,
        // so that other call is not why.
        assert_eq!(
            refused_in_a_right_key(
                expression_of(
                    column("rk"),
                    vec![compared_with(
                        "Expr.xor",
                        expression_of(
                            column("rb"),
                            vec![compared_with(
                                "Expr.xor",
                                expression_from(column("rf"), &[])
                            )],
                        ),
                    )],
                ),
                "^ not allowed on i64 and i64"
            ),
            vec![]
        );
        // The same refusal where the step is no join, which Polars refuses as the tables do.
        let selected = select(vec![xor("a", "f")]);
        assert_eq!(
            excused_by_the_tables_refusing(
                &selected,
                method_location_of("exprs", 0, 0),
                A_BITWISE_OBJECTION
            ),
            vec![]
        );
        // A key that is no join's own: the window's key in a select.
        let windowed = select(vec![expression_of(
            column("a"),
            vec![call(
                "Expr.over",
                vec![("partition_by", many(vec![xor("a", "f")]))],
            )],
        )]);
        let location = at(&[
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(0),
            parameter("partition_by"),
            Segment::Item(0),
            Segment::Method(0),
        ]);
        assert_eq!(
            excused_by_the_tables_refusing(&windowed, location, A_BITWISE_OBJECTION),
            vec![]
        );
    }

    // ----- A division by zero

    const DIVISION_BY_ZERO: &str = "division by zero Decimal";

    /// The case with a `Decimal` as the column `a`.
    fn with_a_decimal(mut case: Case) -> Case {
        case.receiver = Representative::Decimal;
        case
    }

    #[test]
    fn a_division_by_zero_is_excused_where_a_division_is_in_a_case_with_a_decimal() {
        for division in ["Expr.floordiv", "Expr.truediv", "Expr.mod"] {
            let case = with_a_decimal(select(vec![expression_of(
                column("b"),
                vec![compared_with(division, expression_from(column("a"), &[]))],
            )]));
            assert_eq!(
                polars_refuses(&case, None, Stage::Rows, DIVISION_BY_ZERO, Vec::new()),
                vec![Limit::ADivisionByZero],
                "{division}"
            );
        }
        // A division in an expression the expression is given reaches it too.
        let nested = with_a_decimal(select(vec![expression_of(
            column("a"),
            vec![compared_with(
                "Expr.eq",
                expression_of(
                    column("b"),
                    vec![compared_with(
                        "Expr.floordiv",
                        expression_from(column("k"), &[]),
                    )],
                ),
            )],
        )]));
        assert_eq!(
            polars_refuses(&nested, None, Stage::Rows, DIVISION_BY_ZERO, Vec::new()),
            vec![Limit::ADivisionByZero]
        );
        // The Decimal may be the argument column.
        let mut other_side = select(vec![expression_of(
            column("a"),
            vec![compared_with("Expr.mod", expression_from(column("b"), &[]))],
        )]);
        other_side.argument = Representative::Decimal;
        assert_eq!(
            polars_refuses(&other_side, None, Stage::Rows, DIVISION_BY_ZERO, Vec::new()),
            vec![Limit::ADivisionByZero]
        );
    }

    #[test]
    fn a_division_by_zero_of_the_sum_of_no_rows_is_excused_at_the_empty_table() {
        // The sum of no rows is zero, a divisor a table of rows does not give: Polars refuses the
        // empty table, which holds a zero where the sample's rows hold none.
        let case = with_a_decimal(select(vec![expression_of(
            column("b"),
            vec![
                call("Expr.sum", Vec::new()),
                compared_with("Expr.floordiv", expression_from(column("a"), &["Expr.sum"])),
            ],
        )]));
        assert_eq!(
            polars_refuses(&case, None, Stage::Empty, DIVISION_BY_ZERO, Vec::new()),
            vec![Limit::ADivisionByZero]
        );
        // Only the rows and the empty table hold a divisor: the schema holds none, and neither does
        // a location.
        assert_eq!(
            polars_refuses(&case, None, Stage::Schema, DIVISION_BY_ZERO, Vec::new()),
            vec![]
        );
        assert_eq!(
            polars_refuses(
                &case,
                Some(method_location_of("exprs", 0, 0)),
                Stage::Empty,
                DIVISION_BY_ZERO,
                Vec::new()
            ),
            vec![]
        );
    }

    #[test]
    fn a_division_by_zero_is_not_excused_without_a_decimal_nor_a_division_nor_at_a_location() {
        let divided = || {
            select(vec![expression_of(
                column("b"),
                vec![compared_with(
                    "Expr.floordiv",
                    expression_from(column("a"), &[]),
                )],
            )])
        };
        // No Decimal in the case: Polars divides integers and floats by zero without refusing.
        assert_eq!(
            polars_refuses(&divided(), None, Stage::Rows, DIVISION_BY_ZERO, Vec::new()),
            vec![]
        );
        // A refusal that is not of a Decimal.
        assert_eq!(
            polars_refuses(
                &with_a_decimal(divided()),
                None,
                Stage::Rows,
                "division by zero Int64",
                Vec::new()
            ),
            vec![]
        );
        let none = with_a_decimal(select(vec![expression_of(
            column("b"),
            vec![compared_with("Expr.mul", expression_from(column("a"), &[]))],
        )]));
        assert_eq!(
            polars_refuses(&none, None, Stage::Rows, DIVISION_BY_ZERO, Vec::new()),
            vec![]
        );
        let case = with_a_decimal(divided());
        assert_eq!(
            polars_refuses(
                &case,
                Some(method_location_of("exprs", 0, 0)),
                Stage::Rows,
                DIVISION_BY_ZERO,
                Vec::new()
            ),
            vec![]
        );
        assert_eq!(
            polars_refuses(&case, None, Stage::Schema, DIVISION_BY_ZERO, Vec::new()),
            vec![]
        );
        assert_eq!(
            polars_refuses(&case, None, Stage::Rows, "no", Vec::new()),
            vec![]
        );
    }

    // ----- A value beyond a decimal

    const BEYOND_A_DECIMAL: &str = "conversion from `u128` to `decimal[38,0]` failed in column \
        '_POLARS_TMP_PHYS_0' for 1 out of 1 values: [340282366920938463463374607431768211454]";

    /// `a - a == b`: a subtraction, whose negative results wrap in an unsigned dtype, compared with
    /// a column.
    fn a_subtraction_compared() -> Case {
        select(vec![expression_of(
            column("a"),
            vec![
                compared_with("Expr.sub", expression_from(column("a"), &[])),
                compared_with("Expr.eq", expression_from(column("b"), &[])),
            ],
        )])
    }

    #[test]
    fn a_failed_cast_of_a_value_beyond_a_decimal_is_excused_where_a_subtraction_made_it() {
        assert_eq!(
            polars_refuses(
                &a_subtraction_compared(),
                None,
                Stage::Rows,
                BEYOND_A_DECIMAL,
                Vec::new()
            ),
            vec![Limit::AValueBeyondADecimal]
        );
        // A subtraction in an expression the expression is given reaches it too.
        let nested = select(vec![expression_of(
            column("a"),
            vec![compared_with(
                "Expr.eq",
                expression_of(
                    column("k"),
                    vec![compared_with("Expr.sub", expression_from(column("a"), &[]))],
                ),
            )],
        )]);
        assert_eq!(
            polars_refuses(&nested, None, Stage::Rows, BEYOND_A_DECIMAL, Vec::new()),
            vec![Limit::AValueBeyondADecimal]
        );
    }

    #[test]
    fn a_failed_cast_of_a_value_beyond_a_decimal_without_a_subtraction_is_not_excused() {
        // The sample's own values are within a decimal: only a call that makes a
        // value beyond it explains the cast failing.
        let case = select(vec![expression_of(
            column("a"),
            vec![compared_with("Expr.eq", expression_from(column("b"), &[]))],
        )]);
        assert_eq!(
            polars_refuses(&case, None, Stage::Rows, BEYOND_A_DECIMAL, Vec::new()),
            vec![]
        );
    }

    #[test]
    fn only_a_failed_cast_of_a_u128_to_a_decimal_of_the_rows_is_excused() {
        let case = a_subtraction_compared();
        for reason in [
            "conversion from `i64` to `decimal[38,0]` failed in column 'a' for 1 out of 1 values: [1]",
            "conversion from `u128` to `i64` failed in column 'a' for 1 out of 1 values: [1]",
            "cannot compare u128 with decimal[10,2]",
        ] {
            assert_eq!(
                polars_refuses(&case, None, Stage::Rows, reason, Vec::new()),
                vec![],
                "{reason}"
            );
        }
        // A table with no rows holds no value to fail, and Polars saying where it
        // refused the step is another refusal.
        assert_eq!(
            polars_refuses(&case, None, Stage::Empty, BEYOND_A_DECIMAL, Vec::new()),
            vec![]
        );
        assert_eq!(
            polars_refuses(
                &case,
                Some(method_location_of("exprs", 0, 1)),
                Stage::Schema,
                BEYOND_A_DECIMAL,
                Vec::new()
            ),
            vec![]
        );
    }

    // ----- Keys

    #[test]
    fn a_join_key_dtype_is_the_refusal_of_a_join_that_names_a_decimal() {
        let reason = "datatypes of join keys don't match - `a`: decimal[38,2] on left does not match `key`: decimal[10,2] on right";
        let case = join(
            expression_from(column("a"), &[]),
            expression_from(column("key"), &[]),
        );
        assert_eq!(
            polars_refuses(
                &case,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![Limit::AJoinKeyDtype]
        );
        let not_decimal = "datatypes of join keys don't match - `a`: i64 on left";
        assert_eq!(
            polars_refuses(
                &case,
                Some(step_location()),
                Stage::Schema,
                not_decimal,
                Vec::new()
            ),
            vec![]
        );
        let select = select(vec![expression_from(column("a"), &[])]);
        assert_eq!(
            polars_refuses(&select, None, Stage::Schema, reason, Vec::new()),
            vec![]
        );
    }

    #[test]
    fn a_join_key_with_a_null_comparison_at_any_depth_excuses_the_refused_step() {
        let reason = "all join key expressions must be elementwise.";
        // The comparison is one level down, in an operand, and before another.
        let nested = expression_of(
            column("b"),
            vec![compared_with(
                "Expr.le",
                expression_of(
                    column("a"),
                    vec![compared_with("Expr.gt", expression_from(null(), &[]))],
                ),
            )],
        );
        let after_one = expression_of(
            column("rb"),
            vec![
                call("Expr.max", Vec::new()),
                compared_with("Expr.le", expression_from(null(), &[])),
                compared_with("Expr.eq", expression_from(column("rg"), &[])),
            ],
        );
        for key in [nested, after_one] {
            let case = join(key, expression_from(column("key"), &[]));
            assert_eq!(
                polars_refuses(
                    &case,
                    Some(step_location()),
                    Stage::Schema,
                    reason,
                    Vec::new()
                ),
                vec![Limit::ANullComparisonInAKey]
            );
        }
        // A comparison after the null literal with casts between them.
        let after_a_cast = join(
            expression_of(
                null(),
                vec![
                    cast_to(Representative::Null, Vec::new()),
                    compared_with("Expr.lt", expression_from(column("a"), &[])),
                ],
            ),
            expression_from(column("key"), &[]),
        );
        assert_eq!(
            polars_refuses(
                &after_a_cast,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![Limit::ANullComparisonInAKey]
        );
        // An interval with a negative integer as a bound, which Polars decides for what is unsigned
        // and keeps for what is not.
        let negative = join(
            expression_of(
                column("rb"),
                vec![
                    call("Expr.max", Vec::new()),
                    call(
                        "Expr.is_between",
                        vec![
                            (
                                "lower_bound",
                                Value::Expression(expression_from(column("rk"), &[])),
                            ),
                            ("upper_bound", Value::Expression(integer_literal(-1))),
                        ],
                    ),
                ],
            ),
            expression_from(column("key"), &[]),
        );
        assert_eq!(
            polars_refuses(
                &negative,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![Limit::ANullComparisonInAKey]
        );
        // A comparison of missing values with a negative integer, which Polars decides for what is
        // unsigned and keeps for what is not. One with a numeric literal that every dtype holds,
        // which it never decides, is no such comparison.
        let compared_by = |entry: &str, number: i64| {
            join(
                expression_of(
                    column("rb"),
                    vec![
                        call("Expr.max", Vec::new()),
                        compared_with(entry, integer_literal(number)),
                        call(
                            "Expr.sub",
                            vec![(
                                "other",
                                Value::Expression(expression_from(column("rk"), &[])),
                            )],
                        ),
                    ],
                ),
                expression_from(column("key"), &[]),
            )
        };
        assert_eq!(
            polars_refuses(
                &compared_by("Expr.ne_missing", -1),
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![Limit::ANullComparisonInAKey]
        );
        for (entry, number) in [("Expr.ne_missing", 1), ("Expr.ne", -1)] {
            assert_eq!(
                polars_refuses(
                    &compared_by(entry, number),
                    Some(step_location()),
                    Stage::Schema,
                    reason,
                    Vec::new()
                ),
                vec![],
                "{entry}"
            );
        }
        // A key that compares nothing with a null, and another reason.
        let plain = join(
            expression_from(column("a"), &["Expr.cum_max"]),
            expression_from(column("key"), &[]),
        );
        assert_eq!(
            polars_refuses(
                &plain,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![]
        );
        let case = join(
            expression_of(
                column("a"),
                vec![compared_with("Expr.gt", expression_from(null(), &[]))],
            ),
            expression_from(column("key"), &[]),
        );
        assert_eq!(
            polars_refuses(
                &case,
                Some(step_location()),
                Stage::Schema,
                "no",
                Vec::new()
            ),
            vec![]
        );
    }

    #[test]
    fn a_missing_comparison_of_a_column_with_an_integer_no_dtype_holds_is_no_excuse_but_one_of_a_scalar_is()
     {
        let reason = "all join key expressions must be elementwise.";
        let refused_for = |key: Expression| {
            polars_refuses(
                &join(key, expression_from(column("key"), &[])),
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new(),
            )
        };
        let number = |number: i64| call("polars.lit", vec![("value", Value::Integer(number))]);
        for entry in ["Expr.eq_missing", "Expr.ne_missing"] {
            for value in [300, -1] {
                // The walk decides what is compared where it is a value for each row, by its
                // dtype, so a key it took that Polars refuses is none of this limit's.
                assert_eq!(
                    refused_for(expression_of(
                        column("rb"),
                        vec![compared_with(entry, integer_literal(value))]
                    )),
                    vec![],
                    "{entry} of a column and {value}"
                );
                assert_eq!(
                    refused_for(expression_of(
                        number(value),
                        vec![compared_with(entry, expression_from(column("rb"), &[]))]
                    )),
                    vec![],
                    "{entry} of {value} and a column"
                );
                // Where it is a scalar, the dtype of the value decides whether Polars keeps the
                // comparison, which the walk does not follow, so the limit stays.
                assert_eq!(
                    refused_for(expression_of(
                        column("rb"),
                        vec![
                            call("Expr.max", Vec::new()),
                            compared_with(entry, integer_literal(value)),
                            call(
                                "Expr.sub",
                                vec![(
                                    "other",
                                    Value::Expression(expression_from(column("rk"), &[]))
                                )]
                            ),
                        ]
                    )),
                    vec![Limit::ANullComparisonInAKey],
                    "{entry} of an aggregate and {value}"
                );
                assert_eq!(
                    refused_for(expression_of(
                        number(value),
                        vec![
                            compared_with(entry, expression_from(column("rb"), &["Expr.max"])),
                            call(
                                "Expr.sub",
                                vec![(
                                    "other",
                                    Value::Expression(expression_from(column("rk"), &[]))
                                )]
                            ),
                        ]
                    )),
                    vec![Limit::ANullComparisonInAKey],
                    "{entry} of {value} and an aggregate"
                );
            }
        }
    }

    #[test]
    fn a_missing_comparison_of_a_scalar_with_a_float_is_excused_and_a_column_is_not() {
        let reason = "all join key expressions must be elementwise.";
        let refused_for = |key: Expression| {
            polars_refuses(
                &join(key, expression_from(column("key"), &[])),
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new(),
            )
        };
        let float_literal =
            || expression_from(call("polars.lit", vec![("value", Value::Float(1.5))]), &[]);
        let minus_a_column = || {
            call(
                "Expr.sub",
                vec![(
                    "other",
                    Value::Expression(expression_from(column("rk"), &[])),
                )],
            )
        };
        for entry in ["Expr.eq_missing", "Expr.ne_missing"] {
            // The dtype of an aggregate decides whether Polars keeps the comparison, which the walk
            // does not follow.
            assert_eq!(
                refused_for(expression_of(
                    column("rb"),
                    vec![
                        call("Expr.max", Vec::new()),
                        compared_with(entry, float_literal()),
                        minus_a_column(),
                    ]
                )),
                vec![Limit::ANullComparisonInAKey],
                "{entry} of an aggregate"
            );
            // The walk decides a column by its dtype.
            assert_eq!(
                refused_for(expression_of(
                    column("rb"),
                    vec![compared_with(entry, float_literal()), minus_a_column()]
                )),
                vec![],
                "{entry} of a column"
            );
        }
    }

    #[test]
    fn a_missing_comparison_of_a_scalar_with_a_float_that_is_an_integer_is_excused_when_no_dtype_holds_it()
     {
        let reason = "all join key expressions must be elementwise.";
        let refused_for = |literal: Expression| {
            polars_refuses(
                &join(
                    expression_of(
                        column("rb"),
                        vec![
                            call("Expr.max", Vec::new()),
                            compared_with("Expr.ne_missing", literal),
                            call(
                                "Expr.sub",
                                vec![(
                                    "other",
                                    Value::Expression(expression_from(column("rk"), &[])),
                                )],
                            ),
                        ],
                    ),
                    expression_from(column("key"), &[]),
                ),
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new(),
            )
        };
        let float = |number: f64| {
            expression_from(
                call("polars.lit", vec![("value", Value::Float(number))]),
                &[],
            )
        };
        // A float that is an integer some dtype lacks is decided for it, as an integer is.
        assert_eq!(
            refused_for(float(300.0)),
            vec![Limit::ANullComparisonInAKey]
        );
        assert_eq!(refused_for(float(-1.0)), vec![Limit::ANullComparisonInAKey]);
        // One that every dtype holds is not.
        assert_eq!(refused_for(float(100.0)), vec![]);
        // A float or a string given a dtype is cast to it, and is the numeric value that it casts
        // to.
        let literal_with_dtype = |value: Value, representative: Representative| {
            let dtype =
                DocumentDtype::new(representative.example_dtype(), TimeZonePolicy::Validate)
                    .expect("a dtype");
            expression_from(
                call(
                    "polars.lit",
                    vec![("value", value), ("dtype", Value::Dtype(dtype))],
                ),
                &[],
            )
        };
        assert_eq!(
            refused_for(literal_with_dtype(
                Value::Float(300.0),
                Representative::Int16
            )),
            vec![Limit::ANullComparisonInAKey]
        );
        assert_eq!(
            refused_for(literal_with_dtype(
                Value::String("-1".to_owned()),
                Representative::Int8
            )),
            vec![Limit::ANullComparisonInAKey]
        );
        assert_eq!(
            refused_for(literal_with_dtype(
                Value::String("100".to_owned()),
                Representative::Int16
            )),
            vec![]
        );
        // The limit excuses what the walk leaves undecided, and no more: a literal that Polars
        // keeps for every integer dtype is no cause. Floats that do not cast exactly, 16 bit
        // floats, Booleans and non-numeric strings are kept.
        let kept = |value: Value, representative: Representative| {
            refused_for(literal_with_dtype(value, representative))
        };
        assert_eq!(refused_for(float(9_007_199_254_740_992.0)), vec![]);
        assert_eq!(kept(Value::Float(300.0), Representative::Float16), vec![]);
        assert_eq!(kept(Value::Integer(300), Representative::Boolean), vec![]);
        assert_eq!(
            kept(Value::String("300".to_owned()), Representative::String),
            vec![]
        );
        assert_eq!(
            kept(Value::Float(16_777_216.0), Representative::Float32),
            vec![]
        );
        // And an integer above 128 bits of signed integers, which `UInt128` holds, is decided for
        // the unsigned columns.
        assert_eq!(
            kept(
                Value::String("170141183460469231731687303715884105728".to_owned()),
                Representative::UInt128
            ),
            vec![Limit::ANullComparisonInAKey]
        );
    }

    #[test]
    fn shifts_that_total_the_sample_excuse_the_tables_refusing_what_follows_them() {
        let shift = |rows: Option<i64>| {
            call(
                "Expr.shift",
                rows.map(|rows| vec![("n", Value::Expression(integer_expression(rows)))])
                    .unwrap_or_default(),
            )
        };
        let compare = compared_with("Expr.gt", expression_from(column("b"), &[]));
        let case = |shifts: Vec<Call>| {
            let mut methods = shifts;
            methods.push(compare.clone());
            select(vec![expression_of(column("a"), methods)])
        };
        let at_the_comparison = |shifts: usize| method_location_of("exprs", 0, shifts);
        // Three shifts of one row, or one of three, empty the sample.
        let three = case(vec![shift(None), shift(None), shift(None)]);
        assert_eq!(
            tables_refuse(&three, at_the_comparison(3), ROWS, "no"),
            vec![Limit::AShiftThatLeavesNulls]
        );
        let one_of_three = case(vec![shift(Some(3))]);
        assert_eq!(
            tables_refuse(&one_of_three, at_the_comparison(1), ROWS, "no"),
            vec![Limit::AShiftThatLeavesNulls]
        );
        // Fewer leave rows, and the tables' refusal stands.
        let two = case(vec![shift(None), shift(None)]);
        assert_eq!(
            tables_refuse(&two, at_the_comparison(2), ROWS, "no"),
            vec![]
        );
        // The rows are filled, or the refusal is of the schema, or is before them.
        let filled = case(vec![
            shift(None),
            shift(None),
            call(
                "Expr.shift",
                vec![(
                    "fill_value",
                    Value::Expression(expression_from(literal(), &[])),
                )],
            ),
        ]);
        assert_eq!(
            tables_refuse(&filled, at_the_comparison(3), ROWS, "no"),
            vec![]
        );
        assert_eq!(
            tables_refuse(
                &three,
                at_the_comparison(3),
                Some(TableStage::SchemaResolution),
                "no"
            ),
            vec![]
        );
        assert_eq!(
            tables_refuse(&three, at_the_comparison(1), ROWS, "no"),
            vec![]
        );
    }

    #[test]
    fn the_last_of_a_shift_is_null_where_the_sample_has_a_null_there() {
        // The sample's columns are a value, a null and a value. One shift puts the
        // null last, so `b.shift().last()` is null, and three shifts leave only
        // nulls; two shifts put a value last, and no shift leaves the value.
        let shift = || call("Expr.shift", Vec::new());
        let last = || call("Expr.last", Vec::new());
        let item = |methods: Vec<Call>| {
            let mut all = methods;
            all.push(compared_with("Expr.lt", expression_from(column("g"), &[])));
            select(vec![expression_of(column("b"), all)])
        };
        let excused = |methods: Vec<Call>| {
            let at = methods.len();
            tables_refuse(
                &item(methods),
                method_location_of("exprs", 0, at),
                ROWS,
                "no",
            )
        };
        assert_eq!(
            excused(vec![shift(), last()]),
            vec![Limit::AShiftThatLeavesNulls]
        );
        assert_eq!(
            excused(vec![shift(), shift(), shift(), last()]),
            vec![Limit::AShiftThatLeavesNulls]
        );
        assert_eq!(excused(vec![shift(), shift(), last()]), vec![]);
        assert_eq!(excused(vec![last()]), vec![]);
        assert_eq!(excused(vec![shift(), call("Expr.max", Vec::new())]), vec![]);
    }

    /// `select(polars.from_epoch(polars.time(microsecond=subexpression)).<method>)`, where the
    /// method is given a `Datetime` that Polars makes null in each row where a subexpression is.
    fn counting_a_time_of(subexpression: Expression) -> Case {
        let time = call(
            "polars.time",
            vec![("microsecond", Value::Expression(subexpression))],
        );
        counting(expression_of(time, Vec::new()))
    }

    /// `select(polars.from_epoch(counted))`.
    fn counting(counted: Expression) -> Case {
        let epoch = call(
            "polars.from_epoch",
            vec![("column", Value::Expression(counted))],
        );
        select(vec![expression_of(epoch, Vec::new())])
    }

    #[test]
    fn a_datetime_made_of_strings_is_only_nulls_and_one_made_of_a_numeric_column_is_not() {
        // The string of a column is not numeric, so Polars makes a null of it in each row. A cast
        // that the tables refused for the dtype `Time` is given that null.
        assert_eq!(
            excused_by_kept("uncovered-a-shift-that-leaves-nulls--a-moment-made-of-text.case"),
            vec![Limit::AShiftThatLeavesNulls]
        );
        let at_the_root = || at(&[parameter("exprs"), Segment::Item(0), Segment::Root]);
        let said = "casting from Time to Datetime('μs') not supported; consider using `dt.combine`";
        // A numeric column holds a `Time` in each row that has no null: nothing excused.
        assert_eq!(
            tables_refuse(
                &counting_a_time_of(expression_from(column("u"), &[])),
                at_the_root(),
                ROWS,
                said
            ),
            vec![]
        );
        // The sample's null is in the middle row of `a` and `b` only, and the other rows hold one.
        assert_eq!(
            tables_refuse(
                &counting_a_time_of(expression_from(column("a"), &[])),
                at_the_root(),
                ROWS,
                said
            ),
            vec![]
        );
        assert_eq!(
            tables_refuse(
                &counting_a_time_of(expression_from(column("g"), &[])),
                at_the_root(),
                ROWS,
                said
            ),
            vec![Limit::AShiftThatLeavesNulls]
        );
    }

    #[test]
    fn a_drop_of_only_nulls_leaves_no_values_and_a_drop_of_numeric_values_leaves_some() {
        assert_eq!(
            excused_by_kept("uncovered-a-shift-that-leaves-nulls--a-drop-of-only-nulls.case"),
            vec![Limit::AShiftThatLeavesNulls]
        );
        let at_the_root = || at(&[parameter("exprs"), Segment::Item(0), Segment::Root]);
        let said = "casting from Time to Datetime('μs') not supported; consider using `dt.combine`";
        let dropped = |subexpression: &str| {
            counting(expression_of(
                call(
                    "polars.time",
                    vec![(
                        "microsecond",
                        Value::Expression(expression_from(column(subexpression), &[])),
                    )],
                ),
                vec![call("Expr.drop_nulls", Vec::new())],
            ))
        };
        assert_eq!(
            tables_refuse(&dropped("g"), at_the_root(), ROWS, said),
            vec![Limit::AShiftThatLeavesNulls]
        );
        assert_eq!(
            tables_refuse(&dropped("u"), at_the_root(), ROWS, said),
            vec![]
        );
    }

    #[test]
    fn what_polars_gives_all_null_is_only_null_operands_and_what_it_gives_values_is_not() {
        // `g.str.slice(offset=g)` has the string of a column for an offset, which is no integer.
        // Polars thus gives a null in each row. A count since the Unix epoch of the slice is given
        // only nulls, where the tables refused the dtype `String`.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-shift-that-leaves-nulls--a-slice-by-text-that-gives-only-nulls.case"
            ),
            vec![Limit::AShiftThatLeavesNulls]
        );
        let at_the_root = || at(&[parameter("exprs"), Segment::Item(0), Segment::Root]);
        let said =
            "casting from string to datetime is not supported. It was removed in Polars 2.0.";
        let sliced = |offset: Expression| {
            counting(expression_of(
                column("g"),
                vec![call(
                    "Expr.str.slice",
                    vec![("offset", Value::Expression(offset))],
                )],
            ))
        };
        // An integer for the offset keeps the string, which is what the tables refused.
        assert_eq!(
            tables_refuse(&sliced(integer_literal(1)), at_the_root(), ROWS, said),
            vec![]
        );
        assert_eq!(
            tables_refuse(
                &sliced(expression_from(column("g"), &[])),
                at_the_root(),
                ROWS,
                said
            ),
            vec![Limit::AShiftThatLeavesNulls]
        );
    }

    #[test]
    fn the_last_of_a_shift_is_null_only_in_a_column_that_has_the_sample_null() {
        // `a` and `b` hold a null in the middle row, which one shift puts last. The
        // columns `f`, `k`, `g`, `h` and `u` hold no null, so what is last after one
        // shift is a value, and the limit excuses nothing after it. Three shifts
        // leave only nulls whatever the column holds.
        let shift = || call("Expr.shift", Vec::new());
        let last = || call("Expr.last", Vec::new());
        let excused = |root: &str, methods: Vec<Call>| {
            let at = methods.len();
            let mut all = methods;
            all.push(compared_with("Expr.lt", expression_from(column("g"), &[])));
            tables_refuse(
                &select(vec![expression_of(column(root), all)]),
                method_location_of("exprs", 0, at),
                ROWS,
                "no",
            )
        };
        for root in ["a", "b"] {
            assert_eq!(
                excused(root, vec![shift(), last()]),
                vec![Limit::AShiftThatLeavesNulls],
                "{root}"
            );
        }
        for root in ["f", "k", "g", "h", "u"] {
            assert_eq!(excused(root, vec![shift(), last()]), vec![], "{root}");
            assert_eq!(
                excused(root, vec![shift(), shift(), shift(), last()]),
                vec![Limit::AShiftThatLeavesNulls],
                "{root}"
            );
        }
        // After an aggregate there is a scalar, which a shift moves away.
        assert_eq!(
            excused("k", vec![call("Expr.max", Vec::new()), shift(), last()]),
            vec![Limit::AShiftThatLeavesNulls]
        );
    }

    #[test]
    fn a_running_sum_of_a_comparison_with_a_null_is_no_limit_of_the_sample() {
        // In `f > null` then `cum_sum` then `== b`, Polars folds the comparison with a null into a
        // null whatever the rows are. For this reason, what follows the running sum is given a
        // column of nulls however many rows there are. That is a subexpression Polars skips, which
        // a probe settles and no limit excuses.
        let item = |methods: Vec<Call>| {
            let mut all = methods;
            all.push(compared_with("Expr.eq", expression_from(column("b"), &[])));
            select(vec![expression_of(column("f"), all)])
        };
        let null_comparison = || compared_with("Expr.gt", expression_from(null(), &[]));
        let sum = || call("Expr.cum_sum", Vec::new());
        let case = item(vec![null_comparison(), sum()]);
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 2), ROWS, "no"),
            vec![]
        );
    }

    #[test]
    fn what_a_shift_leaves_null_excuses_the_tables_refusing_a_call_it_is_given_to() {
        // `b.first().shift()` is a null, and `k.shift().first()` is the null that the shift left
        // first. A comparison with either is given a null, which Polars allows where the tables
        // refuse the dtype.
        let given = |operand: Expression| {
            select(vec![expression_of(
                column("g"),
                vec![compared_with("Expr.lt", operand)],
            )])
        };
        let shift = |methods: &[&str]| {
            let mut all: Vec<Call> = Vec::new();
            for id in methods {
                all.push(call(id, Vec::new()));
            }
            all
        };
        let at_the_call = method_location_of("exprs", 0, 0);
        let first_then_shift = given(expression_of(
            column("b"),
            shift(&["Expr.first", "Expr.shift"]),
        ));
        assert_eq!(
            tables_refuse(&first_then_shift, at_the_call.clone(), ROWS, "no"),
            vec![Limit::AShiftThatLeavesNulls]
        );
        let shift_then_first = given(expression_of(
            column("k"),
            shift(&["Expr.shift", "Expr.first"]),
        ));
        assert_eq!(
            tables_refuse(&shift_then_first, at_the_call.clone(), ROWS, "no"),
            vec![Limit::AShiftThatLeavesNulls]
        );
        // The first that skips nulls, a shift after a first that is not one, and
        // a first with no shift are not null.
        let skipping = given(expression_of(
            column("k"),
            vec![
                call("Expr.shift", Vec::new()),
                call(
                    "Expr.first",
                    vec![("ignore_nulls", Value::Boolean(Some(true)))],
                ),
            ],
        ));
        assert_eq!(
            tables_refuse(&skipping, at_the_call.clone(), ROWS, "no"),
            vec![]
        );
        let plain = given(expression_of(column("k"), shift(&["Expr.first"])));
        assert_eq!(
            tables_refuse(&plain, at_the_call.clone(), ROWS, "no"),
            vec![]
        );
        // The last after one shift is the sample's null; after two it is a value.
        let last = given(expression_of(
            column("b"),
            shift(&["Expr.shift", "Expr.last"]),
        ));
        assert_eq!(
            tables_refuse(&last, at_the_call.clone(), ROWS, "no"),
            vec![Limit::AShiftThatLeavesNulls]
        );
        let without_the_null = given(expression_of(
            column("k"),
            shift(&["Expr.shift", "Expr.last"]),
        ));
        assert_eq!(
            tables_refuse(&without_the_null, at_the_call.clone(), ROWS, "no"),
            vec![]
        );
        let later = given(expression_of(
            column("k"),
            shift(&["Expr.shift", "Expr.shift", "Expr.last"]),
        ));
        assert_eq!(tables_refuse(&later, at_the_call, ROWS, "no"), vec![]);
    }

    #[test]
    fn a_first_that_skips_nulls_is_null_where_what_it_takes_is_only_nulls() {
        // The sample's columns are a value, a null and a value. A first that
        // skips nulls takes the first value, which is null only when every row
        // is: after three shifts, or after a first of what a shift moved, which
        // is one null. After one or two shifts a value is first.
        let shift = || call("Expr.shift", Vec::new());
        let first = || call("Expr.first", Vec::new());
        let skipping = || {
            call(
                "Expr.first",
                vec![("ignore_nulls", Value::Boolean(Some(true)))],
            )
        };
        let excused = |methods: Vec<Call>| {
            let at = methods.len();
            let mut all = methods;
            all.push(compared_with("Expr.gt", expression_from(column("h"), &[])));
            tables_refuse(
                &select(vec![expression_of(column("b"), all)]),
                method_location_of("exprs", 0, at),
                ROWS,
                "no",
            )
        };
        assert_eq!(
            excused(vec![shift(), first(), skipping()]),
            vec![Limit::AShiftThatLeavesNulls]
        );
        assert_eq!(
            excused(vec![shift(), shift(), shift(), skipping()]),
            vec![Limit::AShiftThatLeavesNulls]
        );
        assert_eq!(excused(vec![shift(), skipping()]), vec![]);
        assert_eq!(excused(vec![shift(), shift(), skipping()]), vec![]);
        assert_eq!(excused(vec![first(), skipping()]), vec![]);
    }

    /// The tables refuse `lt` against the string column `g` after `methods` on the column `root`,
    /// and Polars allows the step: which limits excuse it.
    fn excused_after(root: &str, methods: Vec<Call>) -> Vec<Limit> {
        let at = methods.len();
        let mut all = methods;
        all.push(compared_with("Expr.lt", expression_from(column("g"), &[])));
        tables_refuse(
            &select(vec![expression_of(column(root), all)]),
            method_location_of("exprs", 0, at),
            ROWS,
            "no",
        )
    }

    fn shift_by(rows: i64) -> Call {
        call(
            "Expr.shift",
            vec![("n", Value::Expression(integer_expression(rows)))],
        )
    }

    fn plain(id: &str) -> Call {
        call(id, Vec::new())
    }

    #[test]
    fn a_shift_back_leaves_its_nulls_at_the_end() {
        // Polars: `a.shift(-1)` of a value, a null and a value is `null, 3, null`
        // for the column `a` and `1, 1, 2` -> `1, 2, null` for `k`, and `shift(-2)`
        // of `a` is `3, null, null`. The nulls a negative shift leaves are the
        // last rows, not the first.
        let shifts = [Limit::AShiftThatLeavesNulls];
        // The last row is null after a shift back, whatever the column holds there.
        assert_eq!(
            excused_after("k", vec![shift_by(-1), plain("Expr.last")]),
            shifts
        );
        assert_eq!(
            excused_after("a", vec![shift_by(-2), plain("Expr.last")]),
            shifts
        );
        // The first row is a value: `k.shift(-1)` begins with `1`, and `a.shift(-2)` with `3`.
        assert_eq!(
            excused_after("k", vec![shift_by(-1), plain("Expr.first")]),
            vec![]
        );
        assert_eq!(
            excused_after("a", vec![shift_by(-2), plain("Expr.first")]),
            vec![]
        );
        // A shift back that moves every row leaves only nulls.
        assert_eq!(
            excused_after("k", vec![shift_by(-3), plain("Expr.first")]),
            shifts
        );
        // A shift back, then forward: `a` is `3, null, null`, then `null, 3, null`.
        assert_eq!(
            excused_after("a", vec![shift_by(-2), shift_by(1), plain("Expr.first")]),
            shifts
        );
        assert_eq!(
            excused_after("a", vec![shift_by(-2), shift_by(1), plain("Expr.last")]),
            shifts
        );
        // Forward, then back: `1, null, 3` is `null, 1, null`, then `1, null, null`.
        assert_eq!(
            excused_after("a", vec![shift_by(1), shift_by(-1), plain("Expr.first")]),
            vec![]
        );
        assert_eq!(
            excused_after("a", vec![shift_by(1), shift_by(-1), plain("Expr.last")]),
            shifts
        );
    }

    #[test]
    fn what_a_call_before_a_shift_does_to_the_nulls_decides_what_the_shift_leaves() {
        // Polars: `b.cum_sum()` keeps the null of the sample's middle row, so the
        // last row after a shift is null as it is for the column. `b.cum_count()` is
        // `1, 1, 2` and `b.is_null()` is `false, true, false`: neither holds a null,
        // so the last row after a shift is a value, and the column's null does not
        // reach it.
        let shifts = [Limit::AShiftThatLeavesNulls];
        let last = || plain("Expr.last");
        assert_eq!(
            excused_after("b", vec![plain("Expr.cum_sum"), shift_by(1), last()]),
            shifts
        );
        assert_eq!(
            excused_after("b", vec![plain("Expr.cum_max"), shift_by(1), last()]),
            shifts
        );
        for gives_values in ["Expr.cum_count", "Expr.is_null", "Expr.is_not_null"] {
            assert_eq!(
                excused_after("b", vec![plain(gives_values), shift_by(1), last()]),
                vec![],
                "{gives_values}"
            );
        }
        // A call whose effect on the rows is not known leaves nothing known of them, and Polars,
        // asked of the subexpression alone, gives the last of them as a value and not as a null.
        assert_eq!(excused_after("b", vec![over("k", None), last()]), vec![]);
        // Shifts that empty the rows leave only nulls whatever came before them, as
        // long as the rows are the sample's.
        assert_eq!(
            excused_after(
                "b",
                vec![plain("Expr.cum_count"), shift_by(3), plain("Expr.first")]
            ),
            shifts
        );
    }

    #[test]
    fn a_fill_value_moves_the_rows_and_gives_the_rows_it_fills_a_value() {
        // Polars: `b.shift(1, fill_value=7)` is `7, 1, null`: the row that was
        // moved to the end is the sample's null, and the rows filled are values.
        let shifts = [Limit::AShiftThatLeavesNulls];
        let fills = |with: Expression| {
            call(
                "Expr.shift",
                vec![
                    ("n", Value::Expression(integer_expression(1))),
                    ("fill_value", Value::Expression(with)),
                ],
            )
        };
        let value = || expression_from(literal(), &[]);
        assert_eq!(
            excused_after("b", vec![fills(value()), plain("Expr.last")]),
            shifts
        );
        assert_eq!(
            excused_after("k", vec![fills(value()), plain("Expr.last")]),
            vec![]
        );
        assert_eq!(
            excused_after("k", vec![fills(value()), plain("Expr.first")]),
            vec![]
        );
        // Filled with a null, the first row is null.
        assert_eq!(
            excused_after(
                "k",
                vec![fills(expression_from(null(), &[])), plain("Expr.first")]
            ),
            shifts
        );
    }

    #[test]
    fn a_call_that_broadcasts_an_aggregate_gives_the_sample_rows_again() {
        // Polars: `k.min().sub(k).shift(1)` is `null, 0, 0` and
        // `k.min().over(k).shift(1)` is `null, 1, 1`. The scalar of the aggregate is given to each
        // of the sample's three rows. For this reason, a shift leaves a value last, where one row
        // would be shifted away.
        let shifts = [Limit::AShiftThatLeavesNulls];
        let last = || plain("Expr.last");
        for aggregate in [
            "Expr.min",
            "Expr.max",
            "Expr.sum",
            "Expr.first",
            "Expr.last",
        ] {
            let broadcast =
                |call: Call| excused_after("k", vec![plain(aggregate), call, shift_by(1), last()]);
            assert_eq!(
                broadcast(compared_with("Expr.sub", expression_from(column("k"), &[]))),
                vec![],
                "{aggregate} then sub"
            );
            assert_eq!(broadcast(over("k", None)), vec![], "{aggregate} then over");
        }
        // The scalar alone, shifted, leaves one null.
        assert_eq!(
            excused_after("k", vec![plain("Expr.min"), shift_by(1), last()]),
            shifts
        );
    }

    #[test]
    fn the_minimum_and_maximum_of_only_nulls_are_null_and_the_sum_is_not_known() {
        // Polars: `k.shift(3).min()` and `.max()` are null; `k.shift(3).sum()` is `0` of integers,
        // and `null` of a column of the `Null` dtype.
        let shifts = [Limit::AShiftThatLeavesNulls];
        for id in ["Expr.min", "Expr.max"] {
            assert_eq!(
                excused_after("k", vec![shift_by(3), plain(id)]),
                shifts,
                "{id}"
            );
        }
        for id in ["Expr.sum", "Expr.len"] {
            assert_eq!(
                excused_after("k", vec![shift_by(3), plain(id)]),
                vec![],
                "{id}"
            );
        }
        // One shift leaves a value for them to take.
        assert_eq!(
            excused_after("k", vec![shift_by(1), plain("Expr.min")]),
            vec![]
        );
    }

    #[test]
    fn a_null_in_an_operand_column_carries_through_a_binary_call() {
        // Polars: `b - x` is null where `b` or `x` is, so `b.sub(k)` of the sample's `b`
        // (a value, a null, a value) is `v, null, v`; one shift gives `null, v, null`; and
        // `.mul(a)` of the sample's `a` (a value, a null, a value) is null in every row.
        let shifts = [Limit::AShiftThatLeavesNulls];
        let binary = |id: &str, operand: &str| {
            let operand = expression_from(column(operand), &[]);
            match id {
                "Expr.and_" | "Expr.or_" => call(id, vec![("others", many(vec![operand]))]),
                _ => compared_with(id, operand),
            }
        };
        assert_eq!(
            excused_after(
                "b",
                vec![
                    binary("Expr.sub", "k"),
                    shift_by(1),
                    binary("Expr.mul", "a")
                ]
            ),
            shifts
        );
        // The receiver holds the value the shift moves to the end, and the operand's null
        // is in the middle: each row is null by one or the other.
        assert_eq!(
            excused_after(
                "k",
                vec![
                    binary("Expr.sub", "a"),
                    shift_by(1),
                    binary("Expr.mul", "a")
                ]
            ),
            shifts
        );
        // An operand that holds no null leaves the row the receiver holds a value in.
        assert_eq!(
            excused_after(
                "b",
                vec![
                    binary("Expr.sub", "k"),
                    shift_by(1),
                    binary("Expr.mul", "k")
                ]
            ),
            vec![]
        );
        // So does a literal, which is a scalar, and a column the sample has none of.
        let literal = compared_with("Expr.mul", integer_expression(2));
        assert_eq!(
            excused_after("b", vec![binary("Expr.sub", "k"), shift_by(1), literal]),
            vec![]
        );
        // A null in the operand alone does not empty the rows that the receiver holds.
        assert_eq!(excused_after("k", vec![binary("Expr.mul", "a")]), vec![]);
        // `or` and `and` do not carry a null through: a null with a true is a true. `xor`
        // does, and is left unknown, which only excuses less.
        for id in ["Expr.or_", "Expr.and_", "Expr.xor"] {
            assert_eq!(
                excused_after("k", vec![shift_by(3), binary(id, "f")]),
                vec![],
                "{id}"
            );
        }
        // A call whose effect on the rows is not known leaves nothing known of them, so the
        // null of the operand does not reach them.
        assert_eq!(
            excused_after(
                "k",
                vec![
                    binary("Expr.sub", "a"),
                    over("k", None),
                    binary("Expr.mul", "a")
                ]
            ),
            vec![]
        );
    }

    /// An integer as an expression: a literal of it.
    fn integer_expression(rows: i64) -> Expression {
        expression_from(
            call("polars.lit", vec![("value", Value::Integer(rows))]),
            &[],
        )
    }

    #[test]
    fn a_string_parse_given_no_format_is_excused_in_a_key_only_where_giving_a_format_ends_the_refusal()
     {
        let reason = "all join key expressions must be elementwise.";
        let inferred = expression_of(column("g"), vec![call("Expr.str.to_date", Vec::new())]);
        let case = join(inferred.clone(), expression_from(column("key"), &[]));
        assert_eq!(
            polars_refuses(
                &case,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![Limit::AFormatPolarsInfersInAJoinKey]
        );
        // The control: Polars refuses the case that is given a format no more, so the format was
        // why. Where the parse is given one, the case is its own control and shows nothing.
        let given = expression_of(
            column("g"),
            vec![call(
                "Expr.str.to_date",
                vec![("format", Value::String("%Y-%m-%d".to_owned()))],
            )],
        );
        let case = join(given, expression_from(column("key"), &[]));
        assert_eq!(
            polars_refuses(
                &case,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![]
        );
        // Another key that is no elementwise call is why Polars refuses it still with a format
        // given: the control refuses it, so the limit excuses nothing.
        let case = case_of(call(
            "LazyFrame.join",
            vec![
                ("other", Value::Table("other".to_owned())),
                (
                    "left_on",
                    many(vec![
                        inferred,
                        expression_from(column("k"), &["Expr.cum_max"]),
                    ]),
                ),
                (
                    "right_on",
                    many(vec![
                        expression_from(column("key"), &[]),
                        expression_from(column("rk"), &[]),
                    ]),
                ),
            ],
        ));
        assert_eq!(
            polars_refuses(
                &case,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![]
        );
    }

    #[test]
    fn a_kept_case_of_a_format_polars_infers_in_a_key_is_excused() {
        assert_eq!(
            excused_by_kept("uncovered-a-format-polars-infers-in-a-join-key.case"),
            vec![Limit::AFormatPolarsInfersInAJoinKey]
        );
    }

    #[test]
    fn a_null_comparison_in_one_key_does_not_excuse_what_another_key_may_have_caused() {
        let reason = "all join key expressions must be elementwise.";
        let compared = expression_of(
            column("f"),
            vec![compared_with("Expr.gt", expression_from(null(), &[]))],
        );
        // The other key holds a running value, or an aggregate beside a column,
        // either of which may be why Polars refuses the join.
        for other in [
            expression_from(column("rb"), &["Expr.cum_max"]),
            expression_of(
                column("rb"),
                vec![
                    call("Expr.sum", Vec::new()),
                    compared_with("Expr.gt", expression_from(column("rk"), &[])),
                ],
            ),
        ] {
            let case = case_of(call(
                "LazyFrame.join",
                vec![
                    ("other", Value::Table("other".to_owned())),
                    ("left_on", many(vec![compared.clone(), other])),
                    (
                        "right_on",
                        many(vec![expression_from(column("rk"), &[]); 2]),
                    ),
                ],
            ));
            assert_eq!(
                polars_refuses(
                    &case,
                    Some(step_location()),
                    Stage::Schema,
                    reason,
                    Vec::new()
                ),
                vec![]
            );
        }
        // With the other key plain it is excused, and so it is beside a key that is
        // wholly a scalar, which Polars allows beside an elementwise key.
        let case = join(compared.clone(), expression_from(column("key"), &[]));
        assert_eq!(
            polars_refuses(
                &case,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![Limit::ANullComparisonInAKey]
        );
        let case = case_of(call(
            "LazyFrame.join",
            vec![
                ("other", Value::Table("other".to_owned())),
                (
                    "left_on",
                    many(vec![compared, expression_from(column("rb"), &["Expr.sum"])]),
                ),
                (
                    "right_on",
                    many(vec![expression_from(column("rk"), &[]); 2]),
                ),
            ],
        ));
        assert_eq!(
            polars_refuses(
                &case,
                Some(step_location()),
                Stage::Schema,
                reason,
                Vec::new()
            ),
            vec![Limit::ANullComparisonInAKey]
        );
    }

    #[test]
    fn the_tables_refusing_inside_a_key_that_is_wholly_a_scalar_are_excused() {
        let reason = "all join key expressions must be elementwise.";
        let whole = expression_from(column("a"), &["Expr.cum_max", "Expr.max"]);
        let plain = expression_from(column("a"), &["Expr.cum_max"]);
        let case = join(whole.clone(), plain.clone());
        let refuse = |case: &Case, parameter: &str, reason: &str| {
            tables_refuse(
                case,
                method_location_of(parameter, 0, 0),
                Some(TableStage::SchemaResolution),
                reason,
            )
        };
        assert_eq!(refuse(&case, "left_on", reason), vec![Limit::AScalarInAKey]);
        // The other key is not a scalar, so what is refused in it is refused.
        assert_eq!(refuse(&join(plain, whole), "left_on", reason), vec![]);
        // Another reason.
        assert_eq!(refuse(&case, "left_on", "no"), vec![]);
    }

    #[test]
    fn a_key_that_holds_a_scalar_beside_a_column_is_not_excused() {
        // That key is refused by a rule, and Polars refuses it too.
        let reason = "all join key expressions must be elementwise.";
        let mixed = expression_of(
            column("f"),
            vec![
                call("Expr.cum_max", Vec::new()),
                compared_with("Expr.le", expression_from(column("x"), &["Expr.max"])),
            ],
        );
        let case = join(mixed, expression_from(column("key"), &[]));
        assert_eq!(
            tables_refuse(
                &case,
                method_location_of("left_on", 0, 0),
                Some(TableStage::SchemaResolution),
                reason
            ),
            vec![]
        );
    }

    #[test]
    fn a_window_whose_receiver_holds_a_window_is_a_window_over_a_window() {
        let reason = "window expression with non-elementwise `partition_by` or `order_by` not allowed in aggregation context";
        let chained = select(vec![expression_of(
            column("a"),
            vec![
                over("k", None),
                call("Expr.cum_sum", Vec::new()),
                over("g", None),
            ],
        )]);
        assert_eq!(
            polars_refuses(&chained, None, Stage::Rows, reason, Vec::new()),
            vec![Limit::AWindowOverAWindow]
        );
        // Two windows that are not one over the other, and a window in a key.
        let apart = select(vec![
            expression_of(column("a"), vec![over("k", None)]),
            expression_of(column("b"), vec![over("g", None)]),
        ]);
        assert_eq!(
            polars_refuses(&apart, None, Stage::Rows, reason, Vec::new()),
            vec![]
        );
        let in_a_key = select(vec![expression_of(
            column("a"),
            vec![call(
                "Expr.over",
                vec![(
                    "partition_by",
                    many(vec![expression_of(column("g"), vec![over("k", None)])]),
                )],
            )],
        )]);
        assert_eq!(
            polars_refuses(&in_a_key, None, Stage::Rows, reason, Vec::new()),
            vec![]
        );
        assert_eq!(
            polars_refuses(&chained, None, Stage::Rows, "no", Vec::new()),
            vec![]
        );
    }

    // ----- Locations, schemas, Booleans, pivots

    #[test]
    fn a_hidden_schema_is_excused_inside_an_expression_and_not_at_its_end() {
        let reason = "the schema says Int64 and the rows give UInt128";
        let case = select(vec![expression_from(
            column("a"),
            &["Expr.cum_sum", "Expr.sum"],
        )]);
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 0), ROWS, reason),
            vec![Limit::AHiddenSchema]
        );
        // At the last method of the step's own expression it is the step's schema.
        let last = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            tables_refuse(&last, method_location_of("exprs", 0, 0), ROWS, reason),
            vec![]
        );
        // Another reason.
        assert_eq!(
            tables_refuse(&case, method_location_of("exprs", 0, 0), ROWS, "no"),
            vec![]
        );
    }

    #[test]
    fn a_hidden_schema_is_excused_at_the_end_of_a_sort_key_which_is_no_output_of_the_step() {
        // Polars sorts by a key without making it a column of the step's table. For this reason, a
        // schema that says `Null` where its rows give `Float64` is not seen, even at the last call
        // of the key. A null divided by an integer gives such a schema.
        let reason = "the schema says Null and the rows give Float64";
        let sorted =
            |key: Expression| case_of(call("LazyFrame.sort", vec![("by", many(vec![key]))]));
        let divided = expression_of(
            column("a"),
            vec![compared_with("Expr.truediv", integer_literal(1))],
        );
        assert_eq!(
            tables_refuse(
                &sorted(divided.clone()),
                method_location_of("by", 0, 0),
                ROWS,
                reason
            ),
            vec![Limit::AHiddenSchema]
        );
        // The step's own schema is shown by what it selects, however the key is.
        let selected = select(vec![divided]);
        assert_eq!(
            tables_refuse(&selected, method_location_of("exprs", 0, 0), ROWS, reason),
            vec![]
        );
        // Another reason.
        let divided = expression_of(
            column("a"),
            vec![compared_with("Expr.truediv", integer_literal(1))],
        );
        assert_eq!(
            tables_refuse(&sorted(divided), method_location_of("by", 0, 0), ROWS, "no"),
            vec![]
        );
    }

    #[test]
    fn a_hidden_schema_is_excused_at_the_end_of_a_filters_predicate_which_is_no_output_of_the_step()
    {
        let reason = "the schema says Null and the rows give Float64";
        let divided = expression_of(
            column("a"),
            vec![compared_with("Expr.truediv", integer_literal(1))],
        );
        let filtered = case_of(call(
            "LazyFrame.filter",
            vec![("predicates", many(vec![divided]))],
        ));
        assert_eq!(
            tables_refuse(
                &filtered,
                method_location_of("predicates", 0, 0),
                ROWS,
                reason
            ),
            vec![Limit::AHiddenSchema]
        );
    }

    #[test]
    fn a_hidden_schema_is_excused_at_the_end_of_a_join_key_which_is_no_output_of_the_step() {
        let reason = "the schema says Null and the rows give Float64";
        let divided = expression_of(
            column("a"),
            vec![compared_with("Expr.truediv", integer_literal(1))],
        );
        let joined = join(expression_from(column("key"), &[]), divided.clone());
        assert_eq!(
            tables_refuse(&joined, method_location_of("right_on", 0, 0), ROWS, reason),
            vec![Limit::AHiddenSchema]
        );
        let selected = select(vec![divided]);
        assert_eq!(
            tables_refuse(&selected, method_location_of("exprs", 0, 0), ROWS, reason),
            vec![]
        );
    }

    #[test]
    fn an_unrelated_failed_cast_is_not_excused_in_a_pivots_aggregate() {
        // The pivot's limit is for what a group runs with kernels of its own, not for any
        // cast that fails: a struct that cannot become a struct, or a schema that cannot
        // be cast to the dtype Null, is no kernel of a group.
        let aggregate = expression_of(
            column("a"),
            vec![compared_with("Expr.sub", integer_literal(1))],
        );
        let at_the_call = at(&[parameter("aggregate_function"), Segment::Method(0)]);
        for (stage, reason) in [
            (
                Some(TableStage::Execution),
                "conversion from `struct[2]` to `struct[2]` failed in column 'b' for 2 out of 3 values: [{1,\"a\"}, {3,\"c\"}]",
            ),
            (
                Some(TableStage::SchemaResolution),
                "conversion from `i64` to `null` failed in column 'b'",
            ),
            (
                Some(TableStage::Execution),
                "conversion from `str` to `i32` failed in column 'b' for 2 out of 3 values: [\"1d\", \"2d\"]",
            ),
        ] {
            assert_eq!(
                tables_refuse(
                    &pivot(aggregate.clone()),
                    at_the_call.clone(),
                    stage,
                    reason
                ),
                vec![],
                "{reason}"
            );
        }
    }

    #[test]
    fn a_string_share_of_a_quantile_is_excused_in_a_pivots_aggregate_and_nowhere_else() {
        // A select parses the string "1" into the share that it writes. The aggregate of a pivot
        // evaluates the values of each group, and it refuses the string as not numeric.
        let reason = "expected expression of dtype 'numeric' for quantile, got 'str'";
        let quantile = expression_from(column("a"), &["Expr.quantile"]);
        let case = pivot(quantile.clone());
        assert_eq!(
            polars_refuses(&case, None, Stage::Rows, reason, Vec::new()),
            vec![Limit::AGroupAggregate]
        );
        // The same reason is no excuse in a select, in a pivot whose aggregate holds no quantile,
        // at the empty table, for a refusal Polars placed, or in other words.
        assert_eq!(
            polars_refuses(
                &select(vec![quantile]),
                None,
                Stage::Rows,
                reason,
                Vec::new()
            ),
            vec![]
        );
        let without = pivot(expression_from(column("a"), &["Expr.cum_sum"]));
        assert_eq!(
            polars_refuses(&without, None, Stage::Rows, reason, Vec::new()),
            vec![]
        );
        assert_eq!(
            polars_refuses(&case, None, Stage::Empty, reason, Vec::new()),
            vec![]
        );
        let refusal_at = at(&[parameter("aggregate_function"), Segment::Method(0)]);
        assert_eq!(
            polars_refuses(&case, Some(refusal_at), Stage::Rows, reason, Vec::new()),
            vec![]
        );
        assert_eq!(
            polars_refuses(&case, None, Stage::Rows, "no", Vec::new()),
            vec![]
        );
    }

    #[test]
    fn a_pivot_aggregate_is_excused_by_the_kernel_reason_and_by_the_empty_table_with_one() {
        let case = pivot(expression_from(column("a"), &["Expr.cum_sum"]));
        let at_the_call = at(&[parameter("aggregate_function"), Segment::Method(0)]);
        assert_eq!(
            tables_refuse(
                &case,
                at_the_call.clone(),
                Some(TableStage::Execution),
                "cannot compare string with numeric type (f64)"
            ),
            vec![Limit::AGroupAggregate]
        );
        assert_eq!(
            tables_refuse(&case, at_the_call, Some(TableStage::Execution), "no"),
            vec![]
        );
        assert_eq!(
            polars_refuses(
                &case,
                None,
                Stage::Empty,
                "`cum_max` operation not supported for dtype `null`",
                Vec::new()
            ),
            vec![Limit::AGroupAggregate]
        );
        assert_eq!(
            polars_refuses(
                &case,
                None,
                Stage::Empty,
                "invalid series dtype: expected `Duration`, got `null` for series with name `a`",
                Vec::new()
            ),
            vec![Limit::AGroupAggregate]
        );
        assert_eq!(
            polars_refuses(&case, None, Stage::Empty, "no", Vec::new()),
            vec![]
        );
        // The same reasons in a step that is no pivot.
        let select = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            polars_refuses(
                &select,
                None,
                Stage::Empty,
                "`cum_max` operation not supported for dtype `null`",
                Vec::new()
            ),
            vec![]
        );
    }
    // ----- A cast of a value the dtype cannot hold

    const CAST_NOT_HELD: &str =
        "conversion from `f64` to `u32` failed in column 'a' for 1 out of 1 values: [-7.015253]";

    /// A `cast` to `class`, with the arguments `extra`.
    fn cast_to(class: Representative, extra: Vec<(&str, Value)>) -> Call {
        let dtype =
            DocumentDtype::new(class.example_dtype(), TimeZonePolicy::Validate).expect("a dtype");
        let mut given = vec![("dtype", Value::Dtype(dtype))];
        given.extend(extra);
        call("Expr.cast", given)
    }

    #[test]
    fn a_date_made_of_literals_is_a_value_a_strict_cast_cannot_hold_and_the_cast_is_why() {
        // A date made of the literals 1, 1 and 1.5 is the first of January of the year 1. A cast to
        // an 8-bit integer cannot hold it. Polars casts the literal at schema resolution, and names
        // the scalar and the call that casts it. The tables measured the dates of 1970.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-cast-of-a-value-the-dtype-cannot-hold--a-date-made-of-literals.case"
            ),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
        let scalar = "conversion from `date` to `u8` failed in column 'scalar' for 1 out of 1 values: [0001-01-01]";
        let date = || {
            call(
                "polars.date",
                vec![
                    ("year", Value::Expression(integer_literal(1))),
                    ("month", Value::Expression(integer_literal(1))),
                    ("day", Value::Expression(integer_literal(1))),
                ],
            )
        };
        let strict = select(vec![expression_of(
            date(),
            vec![cast_to(Representative::UInt8, Vec::new())],
        )]);
        let at_the_cast = || method_location_of("exprs", 0, 0);
        // A refusal at the cast that the case holds is the cast's.
        assert_eq!(
            refused_for_a_bound(&strict, Some(at_the_cast()), Stage::Schema, scalar,),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
        // A refusal at another call, or of a column and not of a scalar, is not.
        let elsewhere = select(vec![expression_of(
            date(),
            vec![
                cast_to(Representative::UInt8, Vec::new()),
                call("Expr.cum_sum", Vec::new()),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(
                &elsewhere,
                Some(method_location_of("exprs", 0, 1)),
                Stage::Schema,
                scalar,
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(
                &strict,
                Some(at_the_cast()),
                Stage::Schema,
                "conversion from `date` to `u8` failed in column 'a' for 1 out of 3 values: [0001-01-01]",
            ),
            vec![]
        );
    }

    #[test]
    fn a_failed_cast_is_excused_where_a_strict_cast_is_why() {
        // The cast that is told nothing, and the one told to be strict, refuse a value that its
        // dtype cannot hold; Polars stops refusing once no cast is strict.
        for cast in [
            cast_to(Representative::UInt8, Vec::new()),
            cast_to(
                Representative::UInt8,
                vec![("strict", Value::Boolean(Some(true)))],
            ),
        ] {
            let case = select(vec![expression_of(column("a"), vec![cast])]);
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Rows, CAST_NOT_HELD),
                vec![Limit::ACastOfAValueTheDtypeCannotHold]
            );
        }
        // A cast in what another call is given is the same.
        let nested = select(vec![expression_of(
            column("a"),
            vec![compared_with(
                "Expr.eq",
                expression_of(
                    column("k"),
                    vec![cast_to(Representative::UInt8, Vec::new())],
                ),
            )],
        )]);
        assert_eq!(
            refused_for_a_bound(&nested, None, Stage::Rows, CAST_NOT_HELD),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
    }

    #[test]
    fn a_failed_cast_is_not_excused_by_a_cast_that_gives_a_null_or_wraps_or_by_no_cast() {
        let nothing = [
            // A cast told to give a null where a value does not cast, and one told to wrap.
            select(vec![expression_of(
                column("a"),
                vec![cast_to(
                    Representative::UInt8,
                    vec![("strict", Value::Boolean(Some(false)))],
                )],
            )]),
            select(vec![expression_of(
                column("a"),
                vec![cast_to(
                    Representative::UInt8,
                    vec![("wrap_numerical", Value::Boolean(Some(true)))],
                )],
            )]),
            // A case with no cast at all.
            select(vec![expression_from(column("a"), &["Expr.sqrt"])]),
        ];
        for case in nothing {
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Rows, CAST_NOT_HELD),
                vec![]
            );
        }
    }

    #[test]
    fn a_failed_cast_that_remains_without_a_strict_cast_is_not_the_casts() {
        // A negative exponent fails to become a `u32` whether or not a cast is strict, so the
        // cast is no cause, and the power's limit excuses it alone.
        let case = select(vec![expression_of(
            column("a"),
            vec![
                cast_to(Representative::UInt8, Vec::new()),
                pow_of(integer_literal(-1)),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, NEGATIVE_EXPONENT),
            vec![Limit::ANegativeExponent]
        );
    }

    #[test]
    fn only_a_failed_cast_without_a_location_that_is_not_the_schemas_is_excused_for_a_cast() {
        let case = select(vec![expression_of(
            column("a"),
            vec![cast_to(Representative::UInt8, Vec::new())],
        )]);
        assert_eq!(
            refused_for_a_bound(
                &case,
                None,
                Stage::Rows,
                "cannot compare string with numeric type (i64)"
            ),
            vec![]
        );
        // A refusal that Polars locates at a call is the call's, and one of the schema is no value
        // that fails to cast.
        assert_eq!(
            refused_for_a_bound(
                &case,
                Some(method_location_of("exprs", 0, 0)),
                Stage::Rows,
                CAST_NOT_HELD
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Schema, CAST_NOT_HELD),
            vec![]
        );
        // A table with no rows gets the value that an aggregate over no rows gives.
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Empty, CAST_NOT_HELD),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
    }

    const CLOSE_NOT_HELD: &str = "conversion from `u128` to `i128` failed in column 'a' for 1 out of 1 values: [340282366920938463463374607431768211454]";

    #[test]
    fn a_failed_cast_is_excused_where_a_test_of_closeness_is_why() {
        // The test of closeness casts its operands to the supertype, strictly. Polars stops
        // refusing once a comparison with no cast replaces the test.
        let close =
            |other: Expression| call("Expr.is_close", vec![("other", Value::Expression(other))]);
        let case = select(vec![expression_of(
            column("a"),
            vec![close(expression_from(column("k"), &["Expr.sqrt"]))],
        )]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, CLOSE_NOT_HELD),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
        // A comparison that is no test of closeness is no cause of the failure.
        let comparison = select(vec![expression_of(
            column("a"),
            vec![compared_with(
                "Expr.gt",
                expression_from(column("k"), &["Expr.sqrt"]),
            )],
        )]);
        assert_eq!(
            refused_for_a_bound(&comparison, None, Stage::Rows, CLOSE_NOT_HELD),
            vec![]
        );
    }

    const DIFFERENCE_NOT_HELD: &str = "conversion from `u64` to `i64` failed in column 'g' for 1 out of 1 values: [18446744073709551614]";

    #[test]
    fn a_failed_cast_is_excused_where_a_difference_of_unsigned_integers_is_why() {
        // `diff` casts what it follows to the signed dtype of its result, strictly. It thus refuses
        // the value that a subtraction of unsigned integers wraps to, and accepts the sample's
        // value. Polars stops refusing when no call is a difference.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-cast-of-a-value-the-dtype-cannot-hold--a-difference-of-unsigned-numbers.case"
            ),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
        let difference = select(vec![expression_of(
            column("k"),
            vec![
                compared_with("Expr.sub", expression_from(column("k"), &[])),
                call("Expr.diff", Vec::new()),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(&difference, None, Stage::Rows, DIFFERENCE_NOT_HELD),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
        // A subtraction with no difference after it is no cause of the failure.
        let subtraction = select(vec![expression_of(
            column("k"),
            vec![compared_with("Expr.sub", expression_from(column("k"), &[]))],
        )]);
        assert_eq!(
            refused_for_a_bound(&subtraction, None, Stage::Rows, DIFFERENCE_NOT_HELD),
            vec![]
        );
    }

    const COUNT_NOT_HELD: &str =
        "conversion from `f64` to `u64` failed in column 'k' for 1 out of 1 values: [-2.262654]";

    /// A count of characters that holds a negative float value: the cosine of `k`, cotangent of
    /// which is `-2.26` in the first row.
    fn a_negative_count() -> Expression {
        expression_from(column("k"), &["Expr.cos", "Expr.cot"])
    }

    #[test]
    fn a_failed_cast_is_excused_where_a_count_of_characters_is_why() {
        // Polars casts each count to an integer strictly, and stops refusing once each is the
        // integer 1.
        for (id, parameter) in [
            ("Expr.str.head", "n"),
            ("Expr.str.tail", "n"),
            ("Expr.str.slice", "offset"),
            ("Expr.str.pad_start", "length"),
            ("Expr.str.pad_end", "length"),
            ("Expr.str.zfill", "length"),
        ] {
            let counted = call(id, vec![(parameter, Value::Expression(a_negative_count()))]);
            let case = select(vec![expression_of(column("g"), vec![counted])]);
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Rows, COUNT_NOT_HELD),
                vec![Limit::ACastOfAValueTheDtypeCannotHold],
                "{id}"
            );
        }
        // The length of a slice is cast too, beside an offset that is not the cause.
        let slice = call(
            "Expr.str.slice",
            vec![
                ("offset", Value::Expression(integer_literal(1))),
                ("length", Value::Expression(a_negative_count())),
            ],
        );
        let case = select(vec![expression_of(column("g"), vec![slice])]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, COUNT_NOT_HELD),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
    }

    #[test]
    fn a_failed_cast_is_not_excused_by_a_str_method_that_counts_nothing() {
        // A string that is not asked to count casts nothing, so the failed cast is not its
        // count's, and the control is the case itself.
        let case = select(vec![expression_of(
            column("g"),
            vec![call("Expr.str.to_uppercase", Vec::new())],
        )]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, COUNT_NOT_HELD),
            vec![]
        );
        // A `str` method that is given a column to strip is no count either.
        let stripped = call(
            "Expr.str.strip_chars",
            vec![("characters", Value::Expression(a_negative_count()))],
        );
        let case = select(vec![expression_of(column("g"), vec![stripped])]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, COUNT_NOT_HELD),
            vec![]
        );
    }

    const LITERAL_COUNT_NOT_HELD: &str =
        "conversion from `i128` to `u64` failed in column 'scalar' for 1 out of 1 values: [-1]";

    #[test]
    fn a_failed_cast_of_a_literal_count_is_excused_at_the_schema_where_a_count_is_why() {
        // A literal is a scalar that Polars casts at schema resolution, where a column is cast at
        // execution, so the refusal is of the schema and names the scalar.
        for (id, parameter) in [
            ("Expr.str.pad_start", "length"),
            ("Expr.str.zfill", "length"),
            ("Expr.str.slice", "length"),
        ] {
            let mut given = vec![(parameter, Value::Expression(integer_literal(-1)))];
            if parameter == "length" && id == "Expr.str.slice" {
                given.push(("offset", Value::Expression(integer_literal(1))));
            }
            let case = select(vec![expression_of(column("g"), vec![call(id, given)])]);
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Schema, LITERAL_COUNT_NOT_HELD),
                vec![Limit::ACastOfAValueTheDtypeCannotHold],
                "{id}"
            );
        }
    }

    #[test]
    fn a_failed_cast_at_the_schema_is_excused_only_for_the_scalar_of_a_case_with_a_count() {
        let counted = call(
            "Expr.str.zfill",
            vec![("length", Value::Expression(integer_literal(-1)))],
        );
        let case = select(vec![expression_of(column("g"), vec![counted])]);
        // A column that a cast fails for is the rows', and Polars names it at execution.
        let of_a_column =
            "conversion from `i128` to `u64` failed in column 'k' for 1 out of 1 values: [-1]";
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Schema, of_a_column),
            vec![]
        );
        // A scalar that no count or cast is why: the string is not asked to count anything.
        let plain = select(vec![expression_of(
            column("g"),
            vec![call("Expr.str.to_uppercase", Vec::new())],
        )]);
        assert_eq!(
            refused_for_a_bound(&plain, None, Stage::Schema, LITERAL_COUNT_NOT_HELD),
            vec![]
        );
    }

    // ----- A replacement of columns in a window

    const PATTERN_PER_ROW: &str =
        "not yet implemented: `replace` with a replacement pattern per row";

    fn replace_by(old: Expression, new: Expression) -> Call {
        call(
            "Expr.replace",
            vec![
                ("old", Value::Expression(old)),
                ("new", Value::Expression(new)),
            ],
        )
    }

    #[test]
    fn a_pattern_per_row_is_excused_where_a_window_follows_a_replacement_of_columns() {
        let windowed = select(vec![expression_of(
            column("a"),
            vec![
                replace_by(
                    expression_from(column("k"), &[]),
                    expression_from(column("k"), &[]),
                ),
                call(
                    "Expr.over",
                    vec![(
                        "partition_by",
                        many(vec![expression_from(column("k"), &[])]),
                    )],
                ),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(&windowed, None, Stage::Rows, PATTERN_PER_ROW),
            vec![Limit::AReplacementOfColumnsInAWindow]
        );
    }

    #[test]
    fn an_output_of_another_length_is_excused_where_a_window_follows_a_replacement_of_columns() {
        let windowed = select(vec![expression_of(
            null(),
            vec![
                replace_by(
                    expression_from(column("k"), &[]),
                    expression_from(column("k"), &[]),
                ),
                call(
                    "Expr.over",
                    vec![(
                        "partition_by",
                        many(vec![expression_from(column("k"), &[])]),
                    )],
                ),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(
                &windowed,
                None,
                Stage::Rows,
                "output length of `map` (3) must be equal to the input length (1); consider using `apply` instead"
            ),
            vec![Limit::AReplacementOfColumnsInAWindow]
        );
    }

    #[test]
    fn a_pattern_per_row_is_not_excused_without_a_window_or_without_columns_in_the_replacement() {
        // No window: the columns are one list, which Polars takes.
        let plain = select(vec![expression_of(
            column("a"),
            vec![replace_by(
                expression_from(column("k"), &[]),
                expression_from(column("k"), &[]),
            )],
        )]);
        assert_eq!(
            refused_for_a_bound(&plain, None, Stage::Rows, PATTERN_PER_ROW),
            vec![]
        );
        // A window and a replacement of values that are no column: Polars refuses it for no
        // columns, so they are no cause.
        let literals = select(vec![expression_of(
            column("a"),
            vec![
                replace_by(integer_literal(1), integer_literal(2)),
                call(
                    "Expr.over",
                    vec![(
                        "partition_by",
                        many(vec![expression_from(column("k"), &[])]),
                    )],
                ),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(&literals, None, Stage::Rows, PATTERN_PER_ROW),
            vec![]
        );
    }

    #[test]
    fn an_incomplete_mapping_is_excused_for_a_strict_replacement_given_no_default_only() {
        let reason = "incomplete mapping specified for `replace_strict`";
        let strict = |default: bool| {
            let mut given = vec![
                ("old", Value::Expression(integer_literal(5))),
                ("new", Value::Expression(integer_literal(1))),
            ];
            if default {
                given.push(("default", Value::Expression(integer_literal(2))));
            }
            select(vec![expression_of(
                column("a"),
                vec![call("Expr.replace_strict", given)],
            )])
        };
        assert_eq!(
            refused_for_a_bound(&strict(false), None, Stage::Rows, reason),
            vec![Limit::AStrictReplacementGivenNoDefault]
        );
        // A default maps every value, so the refusal is not for the want of one.
        assert_eq!(
            refused_for_a_bound(&strict(true), None, Stage::Rows, reason),
            vec![]
        );
    }

    // ----- A replacement of every match given a null value

    const NULL_VALUE: &str = "value cannot be 'null' in 'replace' expression";

    fn replacing_every_match_by(value: Call) -> Case {
        let replace = call(
            "Expr.str.replace_all",
            vec![
                ("pattern", Value::Pattern("a".to_owned())),
                ("value", Value::Expression(expression_from(value, &[]))),
            ],
        );
        select(vec![expression_of(column("g"), vec![replace])])
    }

    #[test]
    fn a_null_value_is_excused_for_a_replacement_of_every_match_given_a_null_literal_or_a_column() {
        // A literal is a scalar, and a null of it is refused as Polars refuses it. A column is
        // refused where Polars executes its rows in chunks of one, which the control cannot show:
        // the control is that the value made a string is not refused, which holds for both.
        for value in [null(), column("b")] {
            for stage in [Stage::Rows, Stage::Empty] {
                assert_eq!(
                    refused_for_a_bound(
                        &replacing_every_match_by(value.clone()),
                        None,
                        stage,
                        NULL_VALUE
                    ),
                    vec![Limit::AReplacementOfEveryMatchGivenANullValue]
                );
            }
        }
    }

    #[test]
    fn a_null_value_is_not_excused_for_a_value_that_is_a_string_nor_for_another_replacement() {
        // The value is a string already: the control is the case itself, which shows nothing, so
        // the limit does not apply.
        let string = call("polars.lit", vec![("value", Value::String("x".to_owned()))]);
        assert_eq!(
            refused_for_a_bound(
                &replacing_every_match_by(string),
                None,
                Stage::Rows,
                NULL_VALUE
            ),
            vec![]
        );
        // A replacement of the first match, and a strict one, are not one of every match.
        let first = call(
            "Expr.str.replace",
            vec![
                ("pattern", Value::Pattern("a".to_owned())),
                ("value", Value::Expression(expression_from(null(), &[]))),
            ],
        );
        let case = select(vec![expression_of(column("g"), vec![first])]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, NULL_VALUE),
            vec![]
        );
        // Another refusal of the rows, or one that is at a location, is not the value's.
        assert_eq!(
            refused_for_a_bound(
                &replacing_every_match_by(null()),
                None,
                Stage::Rows,
                "invalid series dtype: expected `String`"
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(
                &replacing_every_match_by(null()),
                Some(Location::of_step(0, None).then(Segment::Parameter("exprs".to_owned()))),
                Stage::Rows,
                NULL_VALUE
            ),
            vec![]
        );
    }

    #[test]
    fn a_null_value_is_excused_for_a_replacement_with_a_negative_count_which_is_every_match() {
        // Polars replaces every match where the count is negative, as `str.replace_all` does, and
        // takes its value as a scalar there too.
        let every = |count: i64| {
            let replace = call(
                "Expr.str.replace",
                vec![
                    ("pattern", Value::Pattern("a".to_owned())),
                    ("value", Value::Expression(expression_from(null(), &[]))),
                    ("n", Value::Integer(count)),
                ],
            );
            select(vec![expression_of(column("g"), vec![replace])])
        };
        assert_eq!(
            excused_by_kept(
                "uncovered-a-replacement-of-every-match-given-a-null-value--a-replacement-with-a-count-below-zero.case"
            ),
            vec![Limit::AReplacementOfEveryMatchGivenANullValue]
        );
        assert_eq!(
            refused_for_a_bound(&every(-1), None, Stage::Rows, NULL_VALUE),
            vec![Limit::AReplacementOfEveryMatchGivenANullValue]
        );
        // The first match, or a few, or none, is no replacement of every match.
        for count in [0, 1, 2] {
            assert_eq!(
                refused_for_a_bound(&every(count), None, Stage::Rows, NULL_VALUE),
                vec![],
                "{count}"
            );
        }
    }

    #[test]
    fn a_part_polars_folds_to_a_null_is_excused_where_removing_the_fold_makes_it_refuse() {
        // In `datetime(year="1d", month=h + null .str.split("a"), day=null, minute=1)`, Polars
        // folds the sum with a null into a null literal. It thus never gets the list of strings
        // that the month would be. The tables refuse to cast such a list to an integer. Without the
        // sum Polars refuses it for the same reason.
        const SLUG: &str = "a-subexpression-polars-folds-to-a-null";
        let reason = "cannot cast List type (inner: 'String', to: 'Int8')";
        assert_eq!(
            slugs(excused_by_kept(
                "uncovered-a-subexpression-polars-folds-to-a-null.case"
            )),
            vec![SLUG]
        );
        let string_of = |value: &str| {
            expression_of(
                call(
                    "polars.lit",
                    vec![("value", Value::String(value.to_owned()))],
                ),
                Vec::new(),
            )
        };
        let datetime = |month: Expression| {
            expression_of(
                call(
                    "polars.datetime",
                    vec![
                        ("year", Value::Expression(string_of("1d"))),
                        ("month", Value::Expression(month)),
                        ("day", Value::Expression(expression_from(null(), &[]))),
                        ("minute", Value::Expression(integer_literal(1))),
                    ],
                ),
                Vec::new(),
            )
        };
        let split = || {
            call(
                "Expr.str.split",
                vec![("by", Value::Expression(string_of("a")))],
            )
        };
        let sum_with_null = || compared_with("Expr.add", expression_from(null(), &[]));
        let at_the_root =
            |item: usize| at(&[parameter("exprs"), Segment::Item(item), Segment::Root]);
        let asked = |items: Vec<Expression>, item: usize| {
            slugs(refused_by_the_tables_at(
                &select(items),
                at_the_root(item),
                reason,
            ))
        };
        // The fold, then the subexpression: excused.
        assert_eq!(
            asked(
                vec![datetime(expression_of(
                    column("h"),
                    vec![sum_with_null(), split()]
                ))],
                0
            ),
            vec![SLUG]
        );
        // The null first, as the receiver of the sum: Polars folds that the same, and the control
        // puts the other operand in the null's place.
        assert_eq!(
            slugs(excused_by_kept(
                "uncovered-a-subexpression-polars-folds-to-a-null--a-null-receiver.case"
            )),
            vec![SLUG]
        );
        assert_eq!(
            asked(
                vec![datetime(expression_of(
                    null(),
                    vec![
                        compared_with("Expr.add", expression_from(column("h"), &[])),
                        split()
                    ]
                ))],
                0
            ),
            vec![SLUG]
        );
        // The null is no receiver where something comes before it, and a null that the sum ends the
        // expression with is still a literal's.
        assert_eq!(
            asked(
                vec![datetime(expression_of(
                    null(),
                    vec![compared_with("Expr.add", expression_from(column("h"), &[]))]
                ))],
                0
            ),
            Vec::<&str>::new()
        );
        // No fold: the control is the case itself, which shows nothing.
        assert_eq!(
            asked(vec![datetime(expression_of(column("h"), vec![split()]))], 0),
            Vec::<&str>::new()
        );
        // The fold ends the expression: the month is then a null literal, which is a literal's.
        assert_eq!(
            asked(
                vec![datetime(expression_of(
                    column("h"),
                    vec![split(), sum_with_null()]
                ))],
                0
            ),
            Vec::<&str>::new()
        );
        // The fold, but the case is not refused for the tables' reason without it: Polars allows a
        // month that is a column, so the fold is no reason it allows the step.
        assert_eq!(
            asked(
                vec![datetime(expression_of(column("k"), vec![sum_with_null()]))],
                0
            ),
            Vec::<&str>::new()
        );
        // A call that follows a fold in its own expression, and is given none, is for the probe.
        assert_eq!(
            slugs(excused_by_kept(
                "stricter-a-running-sum-of-a-null-comparison.case"
            )),
            Vec::<&str>::new()
        );
        // A panic is never the fold's. The exponent is folded to a null, which Polars allows.
        // Without the fold it is the integer `100`, which Polars panics for, as the tables
        // recorded. The limit for a panic excuses it.
        let overflow = "Polars panicked: attempt to exponentiate with overflow";
        let powered = select(vec![expression_of(
            column("k"),
            vec![call(
                "Expr.pow",
                vec![(
                    "exponent",
                    Value::Expression(expression_of(
                        call("polars.lit", vec![("value", Value::Integer(100))]),
                        vec![sum_with_null(), call("Expr.abs", Vec::new())],
                    )),
                )],
            )],
        )]);
        let found = slugs(refused_by_the_tables_at(
            &powered,
            at(&[parameter("exprs"), Segment::Item(0), Segment::Method(0)]),
            overflow,
        ));
        assert!(!found.contains(&SLUG), "{found:?}");
        assert!(found.contains(&"a-panic"), "{found:?}");
        // A fold in another expression of the step is no reason Polars allows this one.
        assert_eq!(
            asked(
                vec![
                    expression_of(column("k"), vec![sum_with_null()]),
                    datetime(expression_of(column("h"), vec![split()])),
                ],
                1
            ),
            Vec::<&str>::new()
        );
    }

    // ----- A replacement of an aggregate in a window key

    const ANOTHER_LENGTH_OF_AN_AGGREGATE: &str =
        "replacement value length (3) does not match string column length (1)";

    /// `b.over(order_by=[ h.max().replace_all(pattern, value) ])`, with the window as `key`.
    fn windowed_replacement(key: &str, value: Call, partition: bool) -> Case {
        let replace = call(
            "Expr.str.replace_all",
            vec![
                ("pattern", Value::Pattern("d".to_owned())),
                ("value", Value::Expression(expression_from(value, &[]))),
            ],
        );
        let keyed = expression_of(column("h"), vec![call("Expr.max", Vec::new()), replace]);
        let window = call(
            "Expr.over",
            vec![(
                if partition {
                    "partition_by"
                } else {
                    "order_by"
                },
                many(vec![keyed]),
            )],
        );
        select(vec![expression_of(column(key), vec![window])])
    }

    #[test]
    fn a_value_of_another_length_is_excused_for_an_aggregate_replaced_in_a_window_key() {
        assert_eq!(
            excused_by_kept("uncovered-a-replacement-of-an-aggregate-in-a-window-key.case"),
            vec![Limit::AReplacementOfAnAggregateInAWindowKey]
        );
        assert_eq!(
            refused_for_a_bound(
                &windowed_replacement("b", column("g"), false),
                None,
                Stage::Rows,
                ANOTHER_LENGTH_OF_AN_AGGREGATE
            ),
            vec![Limit::AReplacementOfAnAggregateInAWindowKey]
        );
    }

    #[test]
    fn a_value_of_another_length_is_not_excused_for_a_string_value_nor_without_a_window() {
        // The value is a string: the control is the case itself, which shows nothing.
        let string = call("polars.lit", vec![("value", Value::String("x".to_owned()))]);
        assert_eq!(
            refused_for_a_bound(
                &windowed_replacement("b", string, false),
                None,
                Stage::Rows,
                ANOTHER_LENGTH_OF_AN_AGGREGATE
            ),
            vec![]
        );
        // No window: the replacement alone is the cause, and Polars treats it as it does in a
        // select.
        let replace = call(
            "Expr.str.replace_all",
            vec![
                ("pattern", Value::Pattern("d".to_owned())),
                (
                    "value",
                    Value::Expression(expression_from(column("g"), &[])),
                ),
            ],
        );
        let alone = select(vec![expression_of(
            column("h"),
            vec![call("Expr.max", Vec::new()), replace],
        )]);
        assert_eq!(
            refused_for_a_bound(&alone, None, Stage::Rows, ANOTHER_LENGTH_OF_AN_AGGREGATE),
            vec![]
        );
        // Another refusal, a location and the schema are not this one.
        let windowed = windowed_replacement("b", column("g"), false);
        assert_eq!(
            refused_for_a_bound(&windowed, None, Stage::Rows, "invalid series dtype"),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(
                &windowed,
                Some(method_location_of("exprs", 0, 0)),
                Stage::Rows,
                ANOTHER_LENGTH_OF_AN_AGGREGATE
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(
                &windowed,
                None,
                Stage::Schema,
                ANOTHER_LENGTH_OF_AN_AGGREGATE
            ),
            vec![]
        );
    }

    // ----- A format the dtype cannot write

    const A_YEAR_OF_A_TIME: &str = "cannot format Time with format '%Y'";
    const A_FORMAT_OF_A_DURATION: &str =
        "format \"%Y\" not supported for Duration type (expected one of 'iso' or 'polars')";
    const NOT_A_FORMAT: &str =
        "'polars' is not a valid `to_string` format for date dtype expressions";

    fn written_with(id: &str, root: Call, format: &str) -> Case {
        let write = call(id, vec![("format", Value::String(format.to_owned()))]);
        select(vec![expression_of(root, vec![write])])
    }

    /// The integer 1 as a literal of `Time`.
    fn time_literal() -> Call {
        let dtype = DocumentDtype::new(
            Representative::Time.example_dtype(),
            TimeZonePolicy::Validate,
        )
        .expect("a dtype");
        call(
            "polars.lit",
            vec![("value", Value::Integer(1)), ("dtype", Value::Dtype(dtype))],
        )
    }

    #[test]
    fn a_format_the_dtype_has_no_field_for_is_excused_at_the_rows_and_the_empty_table() {
        assert_eq!(
            excused_by_kept("uncovered-a-format-the-dtype-cannot-write.case"),
            vec![Limit::AFormatTheDtypeCannotWrite]
        );
        for id in ["Expr.dt.strftime", "Expr.dt.to_string"] {
            for (said, format) in [
                (A_YEAR_OF_A_TIME, "%Y"),
                (A_FORMAT_OF_A_DURATION, "%Y"),
                (NOT_A_FORMAT, "polars"),
            ] {
                for stage in [Stage::Rows, Stage::Empty] {
                    assert_eq!(
                        refused_for_a_bound(
                            &written_with(id, time_literal(), format),
                            None,
                            stage,
                            said
                        ),
                        vec![Limit::AFormatTheDtypeCannotWrite],
                        "{id} {format} {said}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_format_is_not_excused_where_iso_is_refused_too_nor_at_a_location_nor_for_another_reason() {
        // `iso` is the control, and Polars formats a `Time` by it: the case itself shows nothing,
        // so the limit does not apply.
        let case = written_with("Expr.dt.to_string", time_literal(), "iso");
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, A_YEAR_OF_A_TIME),
            vec![]
        );
        // A refusal at a location, in the schema, or for another reason is not this one.
        let case = written_with("Expr.dt.to_string", time_literal(), "%Y");
        assert_eq!(
            refused_for_a_bound(
                &case,
                Some(method_location_of("exprs", 0, 1)),
                Stage::Rows,
                A_YEAR_OF_A_TIME
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Schema, A_YEAR_OF_A_TIME),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, "invalid series dtype"),
            vec![]
        );
        // A case with no writing given a format has no format to blame.
        let other = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            refused_for_a_bound(&other, None, Stage::Rows, A_YEAR_OF_A_TIME),
            vec![]
        );
    }

    // ----- A component of a date that depends on the rows

    const INVALID_TIME: &str = "Invalid time components (0, -2, 0, 1000) supplied";
    const NAN_CAST: &str =
        "conversion from `f64` to `i8` failed in column 'k' for 1 out of 1 values: [NaN]";

    fn replacing(subexpression: &str, value: Expression) -> Case {
        let replace = call(
            "Expr.dt.replace",
            vec![(component_name(subexpression), Value::Expression(value))],
        );
        select(vec![expression_of(column("a"), vec![replace])])
    }

    /// The components of a date by name, as the call is given them.
    fn component_name(subexpression: &str) -> &'static str {
        DATETIME_COMPONENTS
            .into_iter()
            .find(|known| *known == subexpression)
            .expect("a component of a date")
    }

    #[test]
    fn a_part_that_the_rows_decide_is_excused_whether_polars_refuses_it_or_the_tables_do() {
        for name in [
            "uncovered-a-date-component-that-depends-on-the-rows.case",
            "uncovered-a-date-component-that-depends-on-the-rows--a-value-that-does-not-convert.case",
            "uncovered-a-date-component-that-depends-on-the-rows--the-tables-refuse-a-part-polars-runs.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::ADateComponentThatDependsOnTheRows],
                "{name}"
            );
        }
        let case = replacing("minute", expression_from(column("k"), &["Expr.not_"]));
        for (said, stage) in [
            (INVALID_TIME, Stage::Rows),
            (INVALID_TIME, Stage::Empty),
            (NAN_CAST, Stage::Rows),
        ] {
            assert_eq!(
                refused_for_a_bound(&case, None, stage, said),
                vec![Limit::ADateComponentThatDependsOnTheRows],
                "{said}"
            );
        }
    }

    #[test]
    fn a_part_of_a_duration_that_the_rows_decide_is_excused_like_a_part_of_a_date() {
        // In `duration(days=a.not_())` of an unsigned `a`, the subexpression is the bitwise
        // complement of the rows. That value is beyond the signed dtype that the `Duration` casts
        // it to. The tables measured values that every dtype holds.
        let not_held = "conversion from `u64` to `i64` failed in column 'a' for 1 out of 1 values: [18446744073709551614]";
        assert_eq!(
            excused_by_kept(
                "uncovered-a-date-component-that-depends-on-the-rows--a-length-of-time.case"
            ),
            vec![Limit::ADateComponentThatDependsOnTheRows]
        );
        let lasting = |days: Expression| {
            select(vec![expression_of(
                call("polars.duration", vec![("days", Value::Expression(days))]),
                Vec::new(),
            )])
        };
        assert_eq!(
            refused_for_a_bound(
                &lasting(expression_from(column("k"), &["Expr.not_"])),
                None,
                Stage::Rows,
                not_held
            ),
            vec![Limit::ADateComponentThatDependsOnTheRows]
        );
        // A subexpression that is the integer `1` already: the control is the case itself.
        assert_eq!(
            refused_for_a_bound(&lasting(integer_literal(1)), None, Stage::Rows, not_held),
            vec![]
        );
        // A `Duration` given no subexpression has none to cast.
        assert_eq!(
            refused_for_a_bound(
                &select(vec![expression_of(
                    call("polars.duration", Vec::new()),
                    Vec::new()
                )]),
                None,
                Stage::Rows,
                not_held
            ),
            vec![]
        );
    }

    #[test]
    fn a_part_is_not_excused_where_the_integer_1_is_refused_too_nor_at_a_location_nor_for_another_reason()
     {
        // Each subexpression is already the integer `1`: the control is the case itself, which
        // shows nothing.
        let case = replacing("minute", integer_literal(1));
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, INVALID_TIME),
            vec![]
        );
        let case = replacing("minute", expression_from(column("k"), &["Expr.not_"]));
        // A refusal at a location, in the schema, or for another reason is not this one.
        assert_eq!(
            refused_for_a_bound(
                &case,
                Some(method_location_of("exprs", 0, 1)),
                Stage::Rows,
                INVALID_TIME
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Schema, INVALID_TIME),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, "invalid series dtype"),
            vec![]
        );
        // A case with no `dt.replace` given a subexpression has no subexpression to blame.
        let other = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            refused_for_a_bound(&other, None, Stage::Rows, INVALID_TIME),
            vec![]
        );
    }

    #[test]
    fn the_tables_are_blamed_for_a_part_only_where_the_integer_1_is_not_refused_by_them() {
        let kept = |name: &str| {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/allowed_fuzz/regressions")
                .join(name);
            Case::decode(&std::fs::read(path).expect("a kept case")).expect("a case")
        };
        // The pivot's day is `true`, which the tables take as a `Boolean` column: with the integer
        // `1` they stop refusing it for the components.
        let pivot = kept(
            "uncovered-a-date-component-that-depends-on-the-rows--the-tables-refuse-a-part-polars-runs.case",
        );
        assert!(the_tables_stop_refusing_the_components_as_ones(
            &pivot,
            is_a_refusal_of_the_components_of_a_date
        ));
        // Where each subexpression is the integer `1` already, the control is the case itself,
        // which shows nothing. Where no call is given a subexpression there is no control.
        let ones = replacing("day", integer_literal(1));
        assert!(!the_tables_stop_refusing_the_components_as_ones(
            &ones,
            is_a_refusal_of_the_components_of_a_date
        ));
        assert_eq!(
            refused_for_a_date_component_with_ones(&ones, is_a_refusal_of_a_date_component),
            None
        );
        let none = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert!(!the_tables_stop_refusing_the_components_as_ones(
            &none,
            is_a_refusal_of_the_components_of_a_date
        ));
        assert_eq!(
            refused_for_a_date_component_with_ones(&none, is_a_refusal_of_a_date_component),
            None
        );
    }

    const INVALID_DATE: &str = "Invalid date components (1, 1, 0) supplied";

    /// `select(polars.date(year=1, month=1, day=day))`, the components of a date that a function
    /// makes of them.
    fn making_a_date(day: Expression) -> Case {
        let date = call(
            "polars.date",
            vec![
                ("year", Value::Expression(integer_literal(1))),
                ("month", Value::Expression(integer_literal(1))),
                ("day", Value::Expression(day)),
            ],
        );
        select(vec![expression_of(date, Vec::new())])
    }

    /// `select(polars.time(hour=hour))`.
    fn making_a_time(hour: Expression) -> Case {
        let time = call("polars.time", vec![("hour", Value::Expression(hour))]);
        select(vec![expression_of(time, Vec::new())])
    }

    #[test]
    fn a_part_a_function_makes_a_date_of_is_excused_where_polars_refuses_it() {
        let day = expression_from(column("k"), &["Expr.not_"]);
        for (case, said) in [
            (making_a_date(day.clone()), INVALID_DATE),
            (making_a_time(day), INVALID_TIME),
        ] {
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Rows, said),
                vec![Limit::ADateComponentThatDependsOnTheRows],
                "{said}"
            );
        }
    }

    #[test]
    fn a_date_given_components_no_calendar_has_is_excused_though_the_dates_with_ones_are_refused_for_a_cast()
     {
        // `pivot(aggregate=date(300, 1, -1).cast(UInt8))`: a day of -1 is no day, which Polars
        // refuses at execution, and the tables measured days that are. With each subexpression made
        // the integer `1`, the date is the first of January of the year 1. The cast to `UInt8`
        // cannot hold that date. That is a different refusal from the one for the components, so
        // the subexpressions are why.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-date-component-that-depends-on-the-rows--a-date-given-numbers-no-calendar-has.case"
            ),
            vec![Limit::ADateComponentThatDependsOnTheRows]
        );
    }

    #[test]
    fn a_part_a_function_makes_a_date_of_is_not_excused_where_the_integer_1_is_refused_too() {
        // Each subexpression is already the integer `1`: the control is the case itself, which
        // shows nothing.
        let ones = making_a_date(integer_literal(1));
        assert_eq!(
            refused_for_a_bound(&ones, None, Stage::Rows, INVALID_DATE),
            vec![]
        );
        assert_eq!(
            refused_for_a_date_component_with_ones(&ones, is_a_refusal_of_a_date_component),
            None
        );
        // A refusal at a location, in the schema or for another reason is not this one.
        let case = making_a_date(expression_from(column("k"), &["Expr.not_"]));
        assert_eq!(
            refused_for_a_bound(
                &case,
                Some(method_location_of("exprs", 0, 1)),
                Stage::Rows,
                INVALID_DATE
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Schema, INVALID_DATE),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, "invalid series dtype"),
            vec![]
        );
    }

    /// `sort(by=[when(a.is_null()).then(a.dt.replace(day = lit(false))), len()])` over dates: a
    /// sort key of a scalar, whose subexpression Polars never evaluates.
    fn a_component_that_a_scalar_sort_key_skips() -> Case {
        let replace = call(
            "Expr.dt.replace",
            vec![(
                "day",
                Value::Expression(expression_from(
                    call("polars.lit", vec![("value", Value::Boolean(Some(false)))]),
                    &[],
                )),
            )],
        );
        let when = call(
            "polars.when",
            vec![(
                "predicates",
                many(vec![expression_from(column("a"), &["Expr.is_null"])]),
            )],
        );
        let then = call(
            "When.then",
            vec![(
                "statement",
                Value::Expression(expression_of(column("a"), vec![replace])),
            )],
        );
        let key = expression_of(when, vec![then]);
        let length = expression_from(column("a"), &["Expr.len"]);
        let sorted = case_of(call(
            "LazyFrame.sort",
            vec![("by", many(vec![key, length]))],
        ));
        Case {
            receiver: Representative::Date,
            ..sorted
        }
    }

    #[test]
    fn a_part_that_polars_never_evaluates_is_no_part_that_depends_on_the_rows() {
        // The tables refuse the day 0 that `false` is, and Polars allows the case because the key
        // is a scalar that it never evaluates the subexpression of: the limit must not excuse it,
        // for the case run with the day `false` where Polars does evaluate it is allowed
        // too.
        let case = a_component_that_a_scalar_sort_key_skips();
        let prediction = predict(&case);
        assert!(
            matches!(&prediction.verdict, Verdict::Refuses(refused)
                if is_a_refusal_of_the_components_of_a_date(&refused.reason)),
            "{:?}",
            prediction.verdict
        );
        let seen = observe(&case).refusal;
        if crate::polars_threads() > crate::FEW_THREADS {
            assert!(seen.is_none(), "{seen:?}");
            assert_eq!(excused_by(&case), vec![]);
        } else {
            // On few threads Polars does not drop the key of a scalar, and refuses the
            // subexpression as the tables do, so the tables and Polars agree and
            // nothing is excused.
            assert!(
                seen.is_some_and(|seen| is_a_refusal_of_the_components_of_a_date(&seen.reason)),
                "Polars evaluates the key"
            );
        }
    }

    /// `sort(by=[when(a.is_null()).then(a.dt.replace(day = b)), len()])` over dates and strings: a
    /// sort key of a scalar, whose string subexpression, a column, Polars never evaluates.
    fn a_string_component_that_a_scalar_sort_key_skips() -> Case {
        let replace = call(
            "Expr.dt.replace",
            vec![("day", Value::Expression(expression_from(column("b"), &[])))],
        );
        let when = call(
            "polars.when",
            vec![(
                "predicates",
                many(vec![expression_from(column("a"), &["Expr.is_null"])]),
            )],
        );
        let then = call(
            "When.then",
            vec![(
                "statement",
                Value::Expression(expression_of(column("a"), vec![replace])),
            )],
        );
        let key = expression_of(when, vec![then]);
        let length = expression_from(column("a"), &["Expr.len"]);
        let sorted = case_of(call(
            "LazyFrame.sort",
            vec![("by", many(vec![key, length]))],
        ));
        Case {
            receiver: Representative::Date,
            argument: Representative::String,
            structs: Structs::default(),
            ..sorted
        }
    }

    #[test]
    fn a_string_part_is_excused_where_the_tables_refuse_its_cast_and_polars_evaluates_it() {
        assert_eq!(
            excused_by_kept(
                "uncovered-a-date-component-that-depends-on-the-rows--a-text-part-the-tables-refuse.case"
            ),
            vec![Limit::ADateComponentThatDependsOnTheRows]
        );
    }

    #[test]
    fn a_string_part_that_polars_never_evaluates_is_no_part_that_depends_on_the_rows() {
        // The tables refuse the cast of the column of durations that they measured. Polars allows
        // the case because the key is a scalar, so it never evaluates the column. The subexpression
        // is no literal that writes a numeric value, which is what the limit blames. So the limit
        // does not excuse the case. The case executed with the subexpression a non-numeric string
        // is refused, as a literal is cast at schema resolution.
        let case = a_string_component_that_a_scalar_sort_key_skips();
        let prediction = predict(&case);
        assert!(
            matches!(&prediction.verdict, Verdict::Refuses(refused)
                if is_a_failed_cast_of_a_string(&refused.reason)),
            "{:?}",
            prediction.verdict
        );
        let seen = observe(&case).refusal;
        if crate::polars_threads() > crate::FEW_THREADS {
            assert!(seen.is_none(), "{seen:?}");
            assert_eq!(excused_by(&case), vec![]);
        } else {
            // On few threads Polars does not drop the key of a scalar, and refuses the
            // subexpression as the tables do, so the tables and Polars agree and
            // nothing is excused.
            assert!(
                seen.is_some_and(|seen| is_a_failed_cast_of_a_string(&seen.reason)),
                "Polars evaluates the key"
            );
        }
    }

    fn any_call_in_step(step: &Call, found: &dyn Fn(&Call) -> bool) -> bool {
        operands(step).iter().any(|(_, held)| any_call(held, found))
    }

    #[test]
    fn a_string_cast_is_a_part_the_tables_blame_only_where_the_integer_1_ends_the_refusal() {
        // Where each subexpression is the integer `1` already, or none is given, the control is the
        // case itself, which shows nothing.
        let ones = replacing("day", integer_literal(1));
        assert!(!the_tables_stop_refusing_the_components_as_ones(
            &ones,
            is_a_failed_cast_of_a_string
        ));
        // A column is no string literal, whatever it holds. A string literal is one, whatever it
        // writes, because Polars parses it at schema resolution.
        let column_part = replacing("day", expression_from(column("b"), &[]));
        assert!(!any_call_in_step(
            column_part.document.steps()[0].call(),
            &is_given_only_literals_one_a_string
        ));
        for string in ["1", "x"] {
            let literal = replacing(
                "day",
                expression_from(
                    call(
                        "polars.lit",
                        vec![("value", Value::String(string.to_owned()))],
                    ),
                    &[],
                ),
            );
            assert!(any_call_in_step(
                literal.document.steps()[0].call(),
                &is_given_only_literals_one_a_string
            ));
        }
        let none = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            refused_for_a_component_with(
                &none,
                Value::String("x".to_owned()),
                is_a_failed_cast_of_a_string
            ),
            None
        );
    }

    // ----- A `Datetime` beyond the range of a time unit

    const BEYOND_NANOSECONDS: &str = "conversion from `datetime[μs, UTC]` to `datetime[ns, UTC]` failed in column 'a' for 1 out of 1 values: [0001-01-01 00:00:00.000001 UTC]";

    fn cast_the_unit_to(unit: &str) -> Case {
        let cast = call(
            "Expr.dt.cast_time_unit",
            vec![("time_unit", Value::Choice(unit.to_owned()))],
        );
        select(vec![expression_of(column("a"), vec![cast])])
    }

    #[test]
    fn a_datetime_beyond_nanoseconds_is_excused_at_the_rows_and_the_empty_table() {
        assert_eq!(
            excused_by_kept("uncovered-a-datetime-beyond-the-range-of-a-time-unit.case"),
            vec![Limit::ADatetimeBeyondTheRangeOfATimeUnit]
        );
        for stage in [Stage::Rows, Stage::Empty] {
            assert_eq!(
                refused_for_a_bound(&cast_the_unit_to("ns"), None, stage, BEYOND_NANOSECONDS),
                vec![Limit::ADatetimeBeyondTheRangeOfATimeUnit]
            );
        }
    }

    #[test]
    fn a_cast_is_not_excused_for_milliseconds_nor_at_a_location_nor_for_another_reason() {
        // The control is the case itself where the cast is to milliseconds already.
        assert_eq!(
            refused_for_a_bound(
                &cast_the_unit_to("ms"),
                None,
                Stage::Rows,
                BEYOND_NANOSECONDS
            ),
            vec![]
        );
        let case = cast_the_unit_to("ns");
        assert_eq!(
            refused_for_a_bound(
                &case,
                Some(method_location_of("exprs", 0, 1)),
                Stage::Rows,
                BEYOND_NANOSECONDS
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Schema, BEYOND_NANOSECONDS),
            vec![]
        );
        // A cast to another dtype is not the unit's.
        assert_eq!(
            refused_for_a_bound(
                &case,
                None,
                Stage::Rows,
                "conversion from `str` to `i8` failed in column 'a' for 1 out of 1 values: [x]"
            ),
            vec![]
        );
        let other = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            refused_for_a_bound(&other, None, Stage::Rows, BEYOND_NANOSECONDS),
            vec![]
        );
    }

    // ----- A struct with no fields

    const NO_KEY: &str = "at least one key is required in a group_by operation";

    fn tested_after_extracting(pattern: &str, test: &str) -> Case {
        let extract = call(
            "Expr.str.extract_groups",
            vec![("pattern", Value::Pattern(pattern.to_owned()))],
        );
        select(vec![expression_of(
            column("g"),
            vec![extract, call(test, Vec::new())],
        )])
    }

    #[test]
    fn a_group_by_without_a_key_is_not_excused_for_a_struct_with_a_field_nor_at_a_location() {
        // The pattern has a group, so the control is the case itself, which shows nothing.
        for pattern in ["(x)", "(?<n>x)"] {
            assert_eq!(
                refused_for_a_bound(
                    &tested_after_extracting(pattern, "Expr.is_unique"),
                    None,
                    Stage::Rows,
                    NO_KEY
                ),
                vec![],
                "{pattern}"
            );
        }
        // A refusal at a location, or the schema, or another reason is not this one.
        let case = tested_after_extracting("x", "Expr.is_unique");
        assert_eq!(
            refused_for_a_bound(
                &case,
                Some(method_location_of("exprs", 0, 1)),
                Stage::Rows,
                NO_KEY
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Schema, NO_KEY),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, "invalid series dtype"),
            vec![]
        );
    }

    // ----- A string literal beside many replacement values

    const ANOTHER_LENGTH: &str =
        "replacement value length (0) does not match string column length (1)";

    fn replacing_in(string_start: Call, value: Call) -> Case {
        let replace = call(
            "Expr.str.replace",
            vec![
                ("pattern", Value::Pattern("a|d".to_owned())),
                ("value", Value::Expression(expression_from(value, &[]))),
            ],
        );
        select(vec![expression_of(string_start, vec![replace])])
    }

    #[test]
    fn a_value_of_another_length_is_excused_at_the_empty_table_for_a_replacement_of_a_literal() {
        let string = call(
            "polars.lit",
            vec![("value", Value::String("1d".to_owned()))],
        );
        assert_eq!(
            excused_by_kept("uncovered-a-literal-string-beside-many-replacement-values.case"),
            vec![Limit::ALiteralStringBesideManyReplacementValues]
        );
        assert_eq!(
            refused_for_a_bound(
                &replacing_in(string, column("g")),
                None,
                Stage::Empty,
                ANOTHER_LENGTH
            ),
            vec![Limit::ALiteralStringBesideManyReplacementValues]
        );
    }

    #[test]
    fn a_value_of_another_length_is_excused_at_the_rows_where_polars_executes_them_in_one_chunk() {
        // At one thread and at two Polars does not broadcast a literal over the rows either, and
        // refuses the replacement for the lengths of the rows: three, or the two of a chunk.
        let string = call(
            "polars.lit",
            vec![("value", Value::String("1d".to_owned()))],
        );
        for reason in [
            "replacement value length (3) does not match string column length (1)",
            "replacement value length (2) does not match string column length (1)",
        ] {
            assert_eq!(
                refused_for_a_bound(
                    &replacing_in(string.clone(), column("g")),
                    None,
                    Stage::Rows,
                    reason
                ),
                vec![Limit::ALiteralStringBesideManyReplacementValues],
                "{reason}"
            );
        }
    }

    #[test]
    fn a_value_of_another_length_is_not_excused_for_a_column_nor_at_the_schema_nor_at_a_location() {
        let string = || {
            call(
                "polars.lit",
                vec![("value", Value::String("1d".to_owned()))],
            )
        };
        // The string is a column: the control is the case itself, which shows nothing.
        assert_eq!(
            refused_for_a_bound(
                &replacing_in(column("g"), column("h")),
                None,
                Stage::Empty,
                ANOTHER_LENGTH
            ),
            vec![]
        );
        // Only the rows and the empty table hold the literal against a value: a schema holds none.
        assert_eq!(
            refused_for_a_bound(
                &replacing_in(string(), column("g")),
                None,
                Stage::Schema,
                ANOTHER_LENGTH
            ),
            vec![]
        );
        assert_eq!(
            refused_for_a_bound(
                &replacing_in(string(), column("g")),
                Some(method_location_of("exprs", 0, 0)),
                Stage::Empty,
                ANOTHER_LENGTH
            ),
            vec![]
        );
        // Another refusal of the empty table is not this one.
        assert_eq!(
            refused_for_a_bound(
                &replacing_in(string(), column("g")),
                None,
                Stage::Empty,
                "invalid series dtype"
            ),
            vec![]
        );
    }

    // ----- A replacement of more than the first match

    const MORE_THAN_THE_FIRST: &str = "regex replacement with 'n > 1' not yet supported";
    const MORE_THAN_THE_FIRST_OF_MANY: &str =
        "multivalue replacement with 'n > 1' not yet supported";

    fn replacing_matches(pattern: &str, count: Option<i64>, value: Expression) -> Case {
        let mut given = vec![
            ("pattern", Value::Pattern(pattern.to_owned())),
            ("value", Value::Expression(value)),
        ];
        given.extend(count.map(|count| ("n", Value::Integer(count))));
        select(vec![expression_of(
            column("g"),
            vec![call("Expr.str.replace", given)],
        )])
    }

    #[test]
    fn a_count_above_one_is_excused_for_a_replacement_of_a_pattern_or_of_many_values() {
        for (reason, case) in [
            (
                MORE_THAN_THE_FIRST,
                replacing_matches("x*", Some(2), expression_from(column("h"), &[])),
            ),
            (
                MORE_THAN_THE_FIRST_OF_MANY,
                replacing_matches("x", Some(3), expression_from(column("h"), &[])),
            ),
        ] {
            for stage in [Stage::Rows, Stage::Empty] {
                assert_eq!(
                    refused_for_a_bound(&case, None, stage, reason),
                    vec![Limit::AReplacementOfMoreThanTheFirstMatch],
                    "{reason}"
                );
            }
        }
    }

    #[test]
    fn a_count_above_one_is_not_excused_without_one_given_nor_by_another_refusal() {
        // No count is given, or one that replaces the first match or none: the control is the
        // case itself, or Polars refuses it still, so the count is no cause.
        for count in [None, Some(1), Some(0), Some(-1)] {
            let case = replacing_matches("x*", count, expression_from(column("h"), &[]));
            assert_eq!(
                refused_for_a_bound(&case, None, Stage::Rows, MORE_THAN_THE_FIRST),
                vec![],
                "{count:?}"
            );
        }
        // A replacement of every match has no count, and another reason is no count's.
        let case = replacing_matches("x*", Some(2), expression_from(column("h"), &[]));
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, "invalid series dtype"),
            vec![]
        );
    }

    // ----- A drop of NaNs in a window

    const NAN_OF_STRING: &str = "`is_not_nan` operation not supported for dtype `str`";

    #[test]
    fn a_drop_of_nans_beside_a_window_that_does_not_follow_it_is_not_excused() {
        // The window is over another column, in another item, so the drop is not in it.
        let case = select(vec![
            expression_from(column("g"), &["Expr.drop_nans", "Expr.len"]),
            expression_of(
                column("h"),
                vec![
                    call("Expr.first", Vec::new()),
                    call(
                        "Expr.over",
                        vec![(
                            "partition_by",
                            many(vec![expression_from(column("k"), &[])]),
                        )],
                    ),
                ],
            ),
        ]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, NAN_OF_STRING),
            vec![]
        );
    }

    #[test]
    fn a_test_for_nan_of_a_dtype_is_not_excused_without_a_window_or_where_it_is_asked_without_a_drop()
     {
        // No window: Polars leaves the drop out, so a refusal is no drop's.
        let plain = select(vec![expression_from(
            column("g"),
            &["Expr.drop_nans", "Expr.len"],
        )]);
        assert_eq!(
            refused_for_a_bound(&plain, None, Stage::Rows, NAN_OF_STRING),
            vec![]
        );
        // A test for NaN that is asked of a string without a drop is refused with or without it.
        let asked = select(vec![expression_of(
            column("g"),
            vec![
                call("Expr.is_not_nan", Vec::new()),
                call(
                    "Expr.over",
                    vec![(
                        "partition_by",
                        many(vec![expression_from(column("k"), &[])]),
                    )],
                ),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(&asked, None, Stage::Rows, NAN_OF_STRING),
            vec![]
        );
        // The same test asked of a string beside a drop in a window is refused without the drop,
        // which is then no cause.
        let beside = select(vec![
            expression_of(
                column("g"),
                vec![
                    call("Expr.drop_nans", Vec::new()),
                    call("Expr.len", Vec::new()),
                    call(
                        "Expr.over",
                        vec![(
                            "partition_by",
                            many(vec![expression_from(column("k"), &[])]),
                        )],
                    ),
                ],
            ),
            expression_from(column("h"), &["Expr.is_not_nan"]),
        ]);
        assert_eq!(
            refused_for_a_bound(&beside, None, Stage::Rows, NAN_OF_STRING),
            vec![]
        );
    }

    #[test]
    fn a_failed_cast_is_excused_where_a_strict_replacement_asked_for_a_dtype_without_a_default_is_why()
     {
        let replace = |default: bool| {
            let mut given = vec![
                ("old", Value::Expression(expression_from(column("k"), &[]))),
                ("new", Value::Expression(expression_from(column("k"), &[]))),
                (
                    "return_dtype",
                    Value::Dtype(
                        DocumentDtype::new(
                            Representative::UInt8.example_dtype(),
                            TimeZonePolicy::Validate,
                        )
                        .expect("a dtype"),
                    ),
                ),
            ];
            if default {
                given.push((
                    "default",
                    Value::Expression(expression_from(column("k"), &[])),
                ));
            }
            select(vec![expression_of(
                column("a"),
                vec![call("Expr.replace_strict", given)],
            )])
        };
        // The values it lists are bounds too, which the other limit counts.
        assert!(
            refused_for_a_bound(&replace(false), None, Stage::Rows, CAST_NOT_HELD)
                .contains(&Limit::ACastOfAValueTheDtypeCannotHold)
        );
        // Given a default it casts leniently, and refuses no value for a cast.
        assert!(
            !refused_for_a_bound(&replace(true), None, Stage::Rows, CAST_NOT_HELD)
                .contains(&Limit::ACastOfAValueTheDtypeCannotHold)
        );
    }

    #[test]
    fn a_failed_cast_is_excused_where_a_fill_by_a_value_is_why() {
        let fill = call(
            "Expr.fill_null",
            vec![("value", Value::Expression(integer_literal(1)))],
        );
        let case = select(vec![expression_of(column("a"), vec![fill])]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, CLOSE_NOT_HELD),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
        // A fill of NaN casts as a fill by a value does.
        let nan = select(vec![expression_of(
            column("a"),
            vec![call(
                "Expr.fill_nan",
                vec![("value", Value::Expression(integer_literal(1)))],
            )],
        )]);
        assert_eq!(
            refused_for_a_bound(&nan, None, Stage::Rows, CLOSE_NOT_HELD),
            vec![Limit::ACastOfAValueTheDtypeCannotHold]
        );
        // A fill by a strategy is given no value, so it casts nothing.
        let by_a_strategy = select(vec![expression_of(
            column("a"),
            vec![call(
                "Expr.fill_null",
                vec![("strategy", Value::Choice("forward".to_owned()))],
            )],
        )]);
        assert_eq!(
            refused_for_a_bound(&by_a_strategy, None, Stage::Rows, CLOSE_NOT_HELD),
            vec![]
        );
    }
    #[test]
    fn a_control_that_cannot_be_built_shows_nothing_and_no_limit_that_needs_it_applies() {
        // A case with no strict cast, no drop and no explode has nothing to make the control of,
        // so it is no evidence that the call is not the cause, which is not a refusal either.
        let plain = select(vec![expression_from(column("a"), &["Expr.sqrt"])]);
        assert_eq!(
            refused_for_a_failed_cast_without_strict_casts(&plain, false),
            None
        );
        assert_eq!(refused_for_lengths_without_drops(&plain), None);
        assert_eq!(refused_for_lengths_without_explodes(&plain), None);
        assert_eq!(refused_for_a_test_of_nan_without_drops(&plain), None);
        assert_eq!(refused_for_a_pattern_per_row_without_columns(&plain), None);
        assert_eq!(refused_for_a_failed_cast_without_bounds(&plain), None);
    }

    // ----- An interval of null bounds

    fn is_between(lower: Expression, upper: Expression) -> Call {
        call(
            "Expr.is_between",
            vec![
                ("lower_bound", Value::Expression(lower)),
                ("upper_bound", Value::Expression(upper)),
            ],
        )
    }

    #[test]
    fn an_interval_of_null_bounds_is_excused_as_a_literal_where_polars_refuses_columns_of_its_dtype()
     {
        // The null literal of a list dtype as both bounds of a string: Polars folds the interval
        // into a null, and refuses it when the bounds are columns.
        assert_eq!(
            excused_by_kept("uncovered-a-literal--an-interval-of-null-bounds.case"),
            vec![Limit::ALiteral]
        );
    }

    #[test]
    fn an_interval_that_follows_a_null_literal_is_excused_as_a_literal_whatever_its_closed_says() {
        // Polars folds the comparisons of a null literal into nulls, so the interval is allowed
        // where the tables refuse a list for the comparison of its `closed`.
        assert_eq!(
            excused_by_kept("uncovered-a-literal--an-interval-that-follows-a-null-literal.case"),
            vec![Limit::ALiteral]
        );
    }

    #[test]
    fn an_interval_is_not_excused_by_a_bound_that_is_not_a_null_or_by_a_null_beside_another_call() {
        let at_the_interval = method_location_of("exprs", 0, 0);
        let nothing = [
            // No bound is a null literal.
            (
                select(vec![expression_of(
                    column("a"),
                    vec![is_between(
                        expression_from(column("b"), &[]),
                        expression_from(column("k"), &[]),
                    )],
                )]),
                at_the_interval.clone(),
            ),
            // A bound that is numeric, which is no null.
            (
                select(vec![expression_of(
                    column("a"),
                    vec![is_between(
                        integer_literal(1),
                        expression_from(column("k"), &[]),
                    )],
                )]),
                at_the_interval.clone(),
            ),
            // A null literal that is the operand of a comparison, not of an interval.
            (
                select(vec![expression_of(
                    column("a"),
                    vec![compared_with("Expr.eq", expression_from(null(), &[]))],
                )]),
                at_the_interval.clone(),
            ),
            // A null bound of an interval that the tables refuse nothing at: the call refused
            // follows it.
            (
                select(vec![expression_of(
                    column("a"),
                    vec![
                        is_between(
                            expression_from(null(), &[]),
                            expression_from(column("k"), &[]),
                        ),
                        call("Expr.sum", Vec::new()),
                    ],
                )]),
                method_location_of("exprs", 0, 1),
            ),
        ];
        for (case, location) in nothing {
            assert_eq!(
                tables_refuse(
                    &case,
                    location,
                    ROWS,
                    "cannot cast List type (inner: 'String', to: 'String')"
                ),
                vec![]
            );
        }
    }
    // ----- A value a replacement lists

    fn replace_with(id: &str, old: Expression, new: Expression) -> Call {
        let mut given = vec![
            ("old", Value::Expression(old)),
            ("new", Value::Expression(new)),
        ];
        if id == "Expr.replace_strict" {
            given.push((
                "default",
                Value::Expression(expression_from(column("k"), &[])),
            ));
        }
        call(id, given)
    }

    #[test]
    fn a_failed_cast_is_excused_where_a_value_a_replacement_lists_is_why() {
        // The values a replacement lists are cast to the dtype it follows. A value out of range is
        // refused, and Polars stops refusing once they are null.
        for id in ["Expr.replace", "Expr.replace_strict"] {
            for replacement in [
                replace_with(id, integer_literal(300), integer_literal(1)),
                replace_with(id, integer_literal(1), integer_literal(-1)),
            ] {
                let case = select(vec![expression_of(column("a"), vec![replacement])]);
                assert_eq!(
                    refused_for_a_bound(&case, None, Stage::Rows, BOUND_NOT_HELD),
                    vec![Limit::ABoundTheDtypeCannotHold],
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn a_failed_cast_that_remains_without_the_listed_values_is_not_a_replacements() {
        // A negative exponent fails to become a `u32` whether or not a replacement lists a value.
        let case = select(vec![expression_of(
            column("a"),
            vec![
                replace_with("Expr.replace", integer_literal(1), integer_literal(2)),
                pow_of(integer_literal(-1)),
            ],
        )]);
        assert_eq!(
            refused_for_a_bound(&case, None, Stage::Rows, NEGATIVE_EXPONENT),
            vec![Limit::ANegativeExponent]
        );
    }
    // ----- A drop of nulls or of NaNs

    fn refused_for_lengths(case: &Case) -> Vec<Limit> {
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(scope, || {
                    polars_refuses(case, None, Stage::Rows, LENGTHS, Vec::new())
                })
                .expect("a thread")
                .join()
                .expect("the limits are asked")
        })
    }

    #[test]
    fn a_refusal_about_lengths_is_the_drops_where_polars_stops_refusing_once_no_call_drops() {
        // A column that holds a null, with the nulls dropped, is fewer values than the table's
        // rows, beside the columns another item of `with_columns` is.
        for drop in ["Expr.drop_nulls", "Expr.drop_nans"] {
            let case = case_of(call(
                "LazyFrame.with_columns",
                vec![("exprs", many(vec![expression_from(column("a"), &[drop])]))],
            ));
            assert_eq!(
                refused_for_lengths(&case),
                vec![Limit::ADropChangesTheLengths],
                "{drop}"
            );
        }
        // A drop inside what a call is given is the same.
        let nested = case_of(call(
            "LazyFrame.with_columns",
            vec![(
                "exprs",
                many(vec![expression_of(
                    column("a"),
                    vec![compared_with(
                        "Expr.eq",
                        expression_from(column("a"), &["Expr.drop_nulls"]),
                    )],
                )]),
            )],
        ));
        assert_eq!(
            refused_for_lengths(&nested),
            vec![Limit::ADropChangesTheLengths]
        );
    }

    #[test]
    fn what_replaces_by_fewer_values_after_a_drop_is_a_refusal_about_the_drop_and_not_the_rows() {
        let reason =
            "`new` input for `replace` must have the same length as `old` or have length 1";
        let replace = |new: Expression| {
            case_of(call(
                "LazyFrame.select",
                vec![(
                    "exprs",
                    many(vec![expression_of(
                        column("g"),
                        vec![call(
                            "Expr.replace",
                            vec![
                                ("old", Value::Expression(expression_from(column("b"), &[]))),
                                ("new", Value::Expression(new)),
                            ],
                        )],
                    )]),
                )],
            ))
        };
        assert_eq!(
            refused_for_a_bound(
                &replace(expression_from(column("b"), &["Expr.drop_nulls"])),
                None,
                Stage::Rows,
                reason
            ),
            vec![Limit::ADropChangesTheLengths]
        );
        // A replacement given what replaces it after a comparison and a drop: the fill that stands
        // for the drop is refused about lengths for another reason, which is no evidence for the
        // drop, so the control compares the words of the replacement alone.
        assert_eq!(
            excused_by_kept(
                "uncovered-a-drop-changes-the-lengths--what-replaces-after-a-comparison.case"
            ),
            vec![Limit::ADropChangesTheLengths]
        );
        // Without a drop the lengths are the rows' own, and the shared words are no limit's.
        assert_eq!(
            refused_for_a_bound(&replace(integer_literal(1)), None, Stage::Rows, reason),
            vec![]
        );
    }

    #[test]
    fn an_exponent_of_another_length_than_its_base_is_a_refusal_about_lengths() {
        // A power given an exponent of as many values as the table has rows, after a drop that
        // left its base fewer, is refused for the lengths, as a window or another call is.
        let case = case_of(call(
            "LazyFrame.with_columns",
            vec![(
                "exprs",
                many(vec![expression_of(
                    column("a"),
                    vec![
                        call("Expr.drop_nulls", Vec::new()),
                        call(
                            "Expr.pow",
                            vec![(
                                "exponent",
                                Value::Expression(expression_from(column("a"), &[])),
                            )],
                        ),
                    ],
                )]),
            )],
        ));
        assert!(is_lengths(
            "exponent shape: 3 in `pow` expression does not match that of the base: 2"
        ));
        assert_eq!(
            refused_for_a_bound(
                &case,
                None,
                Stage::Rows,
                "exponent shape: 3 in `pow` expression does not match that of the base: 2"
            ),
            vec![Limit::ADropChangesTheLengths]
        );
    }

    #[test]
    fn a_refusal_about_lengths_is_not_the_drops_where_the_case_has_none() {
        let case = case_of(call(
            "LazyFrame.with_columns",
            vec![(
                "exprs",
                many(vec![expression_from(column("a"), &["Expr.cum_sum"])]),
            )],
        ));
        assert!(!refused_for_lengths(&case).contains(&Limit::ADropChangesTheLengths));
    }
    /// A select of a null literal followed by the calls, the first of which is `methods` named.
    fn select_of_a_null_literal(methods: &[&str]) -> Case {
        let then: Vec<String> = methods
            .iter()
            .map(|entry| format!(r#"{{"entry":"{entry}","arguments":{{}}}}"#))
            .collect();
        let text = format!(
            r#"{{"a":"Date","b":"Date","revision":5}}
{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"list":[{{"expression":{{"root":{{"entry":"polars.lit","arguments":{{"value":{{"boolean":null}}}}}},"methods":[{}]}}}}]}}}}}}}}]}}"#,
            then.join(",")
        );
        Case::decode(text.as_bytes()).expect("a case")
    }

    #[test]
    fn a_call_after_a_drop_of_a_null_gives_the_tables_no_rows_to_contradict_the_schema() {
        // The drop leaves no rows, so the rows do not show that the cube root of a null is a float
        // where its schema says the dtype Null. Polars allows it, and the tables refuse it.
        assert_eq!(
            excused_by_kept("uncovered-a-drop-leaves-no-rows.case"),
            vec![Limit::ADropLeavesNoRows]
        );
        let case = select_of_a_null_literal(&["Expr.drop_nulls", "Expr.cbrt"]);
        assert_eq!(excused_by(&case), vec![Limit::ADropLeavesNoRows]);
    }

    #[test]
    fn a_call_before_a_drop_of_a_null_is_not_excused_by_the_drop() {
        // The drop follows the cube root, so it leaves no rows of what the root gave and the
        // call before it is no call after a drop: the limit is no cause of what Polars shows.
        let case = select_of_a_null_literal(&["Expr.cbrt", "Expr.drop_nulls", "Expr.cbrt"]);
        assert!(!excused_by(&case).contains(&Limit::ADropLeavesNoRows));
        let case = select_of_a_null_literal(&["Expr.cbrt", "Expr.drop_nulls"]);
        assert!(!excused_by(&case).contains(&Limit::ADropLeavesNoRows));
    }
    // ----- A gather beyond the rows

    const AN_INDEX_OUT_OF_BOUNDS_SAID: &str = "gather indices are out of bounds";

    #[test]
    fn an_index_out_of_bounds_is_excused_where_each_gather_is_why_in_a_select_a_filter_and_a_pivot()
    {
        for name in [
            "uncovered-a-gather-index-out-of-bounds.case",
            "uncovered-a-gather-index-out-of-bounds--in-a-filter.case",
            "uncovered-a-gather-index-out-of-bounds--in-a-pivot-aggregate.case",
            "uncovered-a-gather-index-out-of-bounds--in-a-list-get.case",
            "uncovered-a-gather-index-out-of-bounds--in-an-arr-get.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::AGatherIndexOutOfBounds],
                "{name}"
            );
        }
    }

    #[test]
    fn an_index_out_of_bounds_is_not_excused_where_nothing_gathers_nor_where_it_is_another_refusal()
    {
        let no_gather = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            polars_refuses(
                &no_gather,
                None,
                Stage::Rows,
                AN_INDEX_OUT_OF_BOUNDS_SAID,
                Vec::new()
            ),
            Vec::<Limit>::new()
        );
        let gather = select(vec![expression_of(
            column("g"),
            vec![call(
                "Expr.gather",
                vec![(
                    "indices",
                    Value::Expression(expression_from(column("b"), &[])),
                )],
            )],
        )]);
        for reason in [
            "dtype `null` has no time unit",
            "invalid series dtype: expected `UInt32`, got `str`",
        ] {
            assert_eq!(
                polars_refuses(&gather, None, Stage::Rows, reason, Vec::new()),
                Vec::<Limit>::new(),
                "{reason}"
            );
        }
        // A gather that is already told to give a null cannot be why, and is no control.
        let telling = select(vec![expression_of(
            column("g"),
            vec![call(
                "Expr.gather",
                vec![
                    (
                        "indices",
                        Value::Expression(expression_from(column("b"), &[])),
                    ),
                    ("null_on_oob", Value::Boolean(Some(true))),
                ],
            )],
        )]);
        assert_eq!(
            polars_refuses(
                &telling,
                None,
                Stage::Rows,
                AN_INDEX_OUT_OF_BOUNDS_SAID,
                Vec::new()
            ),
            Vec::<Limit>::new()
        );
    }

    #[test]
    fn a_get_told_to_give_a_null_is_no_cause_of_an_index_out_of_bounds() {
        for entry in ["Expr.list.get", "Expr.arr.get"] {
            let telling = select(vec![expression_of(
                column("g"),
                vec![call(
                    entry,
                    vec![
                        (
                            "index",
                            Value::Expression(expression_from(column("b"), &[])),
                        ),
                        ("null_on_oob", Value::Boolean(Some(true))),
                    ],
                )],
            )]);
            for reason in [
                "get index is out of bounds",
                "get index 5 is out of bounds for array of width 2",
            ] {
                assert_eq!(
                    polars_refuses(&telling, None, Stage::Rows, reason, Vec::new()),
                    Vec::<Limit>::new(),
                    "{entry}: {reason}"
                );
            }
        }
    }

    // ----- A count no index holds, in the step of a list's gather_every

    #[test]
    fn a_step_beyond_an_index_of_a_list_is_excused_where_each_count_is_why() {
        assert_eq!(
            excused_by_kept("uncovered-a-count-no-index-holds--in-a-gather-every.case"),
            vec![Limit::ACountNoIndexHolds]
        );
    }

    // ----- A width the sub-lists do not have

    #[test]
    fn an_array_width_is_excused_where_the_sub_lists_do_not_have_it() {
        for name in [
            "uncovered-an-array-width-the-lists-do-not-have.case",
            "uncovered-an-array-width-the-lists-do-not-have--in-a-pivot-aggregate.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::AnArrayWidthTheListsDoNotHave],
                "{name}"
            );
        }
    }

    #[test]
    fn a_width_is_no_cause_where_no_to_array_has_it() {
        let no_array = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            polars_refuses(
                &no_array,
                None,
                Stage::Rows,
                "not all elements have the specified width 2",
                Vec::new()
            ),
            Vec::<Limit>::new()
        );
        assert_eq!(
            width_named("not all elements have the specified width 2"),
            Some(2)
        );
        assert_eq!(width_named("a width of 2"), None);
    }

    // ----- A null given as the element of a count

    #[test]
    fn a_null_element_the_tables_cannot_cast_is_excused_where_the_null_is_why() {
        assert_eq!(
            excused_by_kept("uncovered-a-null-element-of-a-count.case"),
            vec![Limit::ANullElementOfACount]
        );
        assert_eq!(
            excused_by_kept("uncovered-a-null-element-of-a-count--a-null-with-another-dtype.case"),
            vec![Limit::ANullElementOfACount]
        );
    }

    // ----- A sample beyond what it follows

    const A_SAMPLE_BEYOND_SAID: &str = "cannot take a larger sample than the total population when `with_replacement=false` (sample size: 4, population: 3)";

    /// `select(a.sample(<arguments>))`.
    fn sampled(entry: &str, arguments: Vec<(&str, Value)>) -> Case {
        select(vec![expression_of(
            column("a"),
            vec![call(entry, arguments)],
        )])
    }

    /// An integer literal as an expression.
    fn a_count(number: i64) -> Value {
        Value::Expression(expression_of(
            call("polars.lit", vec![("value", Value::Integer(number))]),
            Vec::new(),
        ))
    }

    #[test]
    fn a_sample_beyond_what_it_follows_is_excused_where_each_sample_is_why() {
        for name in [
            "uncovered-a-sample-beyond-what-it-follows.case",
            "uncovered-a-sample-beyond-what-it-follows--in-a-list-sample.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::ASampleBeyondWhatItFollows],
                "{name}"
            );
        }
    }

    #[test]
    fn a_sample_is_no_cause_where_it_draws_with_replacement_nor_where_nothing_is_sampled() {
        let beyond = sampled("Expr.sample", vec![("n", a_count(4))]);
        assert_eq!(
            polars_refuses(&beyond, None, Stage::Rows, A_SAMPLE_BEYOND_SAID, Vec::new()),
            vec![Limit::ASampleBeyondWhatItFollows]
        );
        // The share of a list outside 0 to 1 has its own words, which it is excused for too.
        let share = sampled(
            "Expr.list.sample",
            vec![(
                "fraction",
                Value::Expression(expression_of(
                    call("polars.lit", vec![("value", Value::Float(1.5))]),
                    Vec::new(),
                )),
            )],
        );
        assert_eq!(
            polars_refuses(
                &share,
                None,
                Stage::Schema,
                "fraction must be between 0.0 and 1.0, got: 1.5",
                Vec::new()
            ),
            vec![Limit::ASampleBeyondWhatItFollows]
        );
        // Another refusal of the same case is excused by nothing, and a sample told to draw with
        // replacement is no sample whose size is why.
        assert_eq!(
            polars_refuses(&beyond, None, Stage::Rows, "another refusal", Vec::new()),
            Vec::<Limit>::new()
        );
        let replacing = sampled(
            "Expr.sample",
            vec![
                ("n", a_count(4)),
                ("with_replacement", Value::Boolean(Some(true))),
            ],
        );
        assert_eq!(
            polars_refuses(
                &replacing,
                None,
                Stage::Rows,
                A_SAMPLE_BEYOND_SAID,
                Vec::new()
            ),
            Vec::<Limit>::new()
        );
        let none = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            polars_refuses(&none, None, Stage::Rows, A_SAMPLE_BEYOND_SAID, Vec::new()),
            Vec::<Limit>::new()
        );
    }

    #[test]
    fn the_control_of_a_sample_is_none_where_the_guard_holds_the_case_it_would_ask() {
        // A thousand and one values without replacement is a case that is asked, and refused for
        // what it follows; the control draws them with replacement, which the guard holds, so that
        // there is none and nothing is asked of Polars.
        let past = sampled("Expr.sample", vec![("n", a_count(1_001))]);
        assert_eq!(case_with_samples_that_replace(&past), None);
        assert_eq!(
            polars_refuses(&past, None, Stage::Rows, A_SAMPLE_BEYOND_SAID, Vec::new()),
            Vec::<Limit>::new()
        );
        // Four values are asked with replacement, and a case that is told to already is its own.
        let within = sampled("Expr.sample", vec![("n", a_count(4))]);
        let control = case_with_samples_that_replace(&within).expect("a control");
        assert!(
            control
                .document
                .write()
                .contains("\"with_replacement\":{\"boolean\":true}")
        );
        assert_eq!(
            changed(case_with_samples_that_replace(&control), &control),
            None
        );
    }

    // ----- An element the receiver cannot take

    /// Polars' refusal of a float literal without an explicit dtype beside `Float32`.
    const A_DYN_FLOAT_SAID: &str = "cannot cast losslessly from dyn float to f32";

    #[test]
    fn an_element_the_receiver_cannot_take_is_excused_where_the_numeric_literal_is_why() {
        for name in [
            "uncovered-an-element-the-receiver-cannot-take.case",
            "uncovered-an-element-the-receiver-cannot-take--an-integer-a-float-does-not-hold.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::AnElementTheReceiverCannotTake],
                "{name}"
            );
        }
    }

    #[test]
    fn an_element_with_a_dtype_of_its_own_is_refused_by_the_tables_and_is_no_cause() {
        let case = kept_case("uncovered-an-element-the-receiver-cannot-take.case");
        let said =
            |stage: Stage, reason: &str| polars_refuses(&case, None, stage, reason, Vec::new());
        assert_eq!(
            said(Stage::Schema, A_DYN_FLOAT_SAID),
            vec![Limit::AnElementTheReceiverCannotTake]
        );
        assert_eq!(
            said(Stage::Schema, "cannot cast 300 losslessly to i8"),
            vec![Limit::AnElementTheReceiverCannotTake]
        );
        // What Polars says of an element that has a dtype, or of a string, names the dtypes it
        // casts between. The tables refuse such an element already, and it is a different thing
        // from a numeric literal without an explicit dtype.
        for reason in [
            "cannot cast losslessly from f64 to f32",
            "cannot cast losslessly from f32 to dyn float",
            "cannot cast losslessly from str to f64",
            "cannot cast 1 losslessly",
            "another refusal",
        ] {
            assert_eq!(said(Stage::Schema, reason), Vec::<Limit>::new(), "{reason}");
        }
        // The words are of the schema, which is where Polars works the cast out.
        assert_eq!(said(Stage::Rows, A_DYN_FLOAT_SAID), Vec::<Limit>::new());
        // No `index_of` is given the literal, so nothing is why.
        let none = select(vec![expression_from(column("a"), &["Expr.cum_sum"])]);
        assert_eq!(
            polars_refuses(&none, None, Stage::Schema, A_DYN_FLOAT_SAID, Vec::new()),
            Vec::<Limit>::new()
        );
    }

    // ----- Structs

    #[test]
    fn a_count_no_rows_change_is_a_limit_and_a_count_that_the_rows_decide_is_not() {
        let location = at(&[
            Segment::Parameter("predicates".to_owned()),
            Segment::Item(0),
        ]);
        let reason = "it cannot end here: An expression whose length the data or the arguments decide, neither 1 nor the height of the table, cannot end in `filter`: lengths don't match: zip node received non-equal length inputs";
        // The values of a test of a struct are never null, so their count is one on any rows.
        let constant = filtered(expression_from(
            call(
                "polars.struct",
                vec![("exprs", many(vec![expression_from(column("g"), &[])]))],
            ),
            &["Expr.is_null", "Expr.value_counts", "Expr.is_null"],
        ));
        assert_eq!(
            tables_refuse(
                &constant,
                location.clone(),
                Some(TableStage::Execution),
                reason
            ),
            vec![Limit::ACountNoRowsChange]
        );
        // The values that differ of a column that holds some are two on rows with a null in them,
        // which is a count that the rows decide, by design and no limit.
        let decided = filtered(expression_from(
            column("g"),
            &["Expr.is_not_null", "Expr.value_counts", "Expr.is_not_null"],
        ));
        assert_eq!(
            tables_refuse(&decided, location, Some(TableStage::Execution), reason),
            vec![]
        );
    }

    #[test]
    fn two_counts_that_no_rows_change_are_one_limit_where_every_control_leaves_the_case_allowed() {
        let location = at(&[
            Segment::Parameter("predicates".to_owned()),
            Segment::Item(0),
        ]);
        let reason = "it cannot end here: An expression whose length the data or the arguments decide, neither 1 nor the height of the table, cannot end in `filter`: lengths don't match: zip node received non-equal length inputs";
        let two = filtered(expression_from(
            call(
                "polars.struct",
                vec![("exprs", many(vec![expression_from(column("g"), &[])]))],
            ),
            &[
                "Expr.is_null",
                "Expr.value_counts",
                "Expr.is_null",
                "Expr.value_counts",
                "Expr.is_null",
            ],
        ));
        assert_eq!(
            tables_refuse(&two, location, Some(TableStage::Execution), reason),
            vec![Limit::ACountNoRowsChange]
        );
    }

    #[test]
    fn a_struct_compared_in_a_predicate_is_why_polars_allows_a_branch_the_tables_refuse() {
        assert_eq!(
            excused_by_kept("uncovered-a-struct-taken-for-a-predicate.case"),
            vec![Limit::AStructTakenForAPredicate]
        );
        // The same branch under a predicate that is no comparison of a struct is no case of it.
        let text =
            String::from_utf8(kept_case("uncovered-a-struct-taken-for-a-predicate.case").encode())
                .expect("text");
        let plain = text.replace(r#""entry":"Expr.eq""#, r#""entry":"Expr.is_null""#);
        assert_ne!(plain, text);
        if let Ok(other) = Case::decode(plain.as_bytes()) {
            assert!(!excused_by(&other).contains(&Limit::AStructTakenForAPredicate));
        }
    }

    #[test]
    fn a_struct_of_literals_written_as_a_string_is_a_scalar_no_replacement_broadcasts() {
        for name in [
            "uncovered-a-literal-string-beside-many-replacement-values--a-struct-of-literals-written-as-text.case",
            "uncovered-a-literal-string-beside-many-replacement-values--a-struct-of-literals-written-as-the-prefix.case",
        ] {
            assert_eq!(
                excused_by_kept(name),
                vec![Limit::ALiteralStringBesideManyReplacementValues],
                "{name}"
            );
        }
    }

    #[test]
    fn a_numeric_value_written_as_json_is_the_cause_of_a_refusal_to_parse_a_string_in_a_pivot() {
        let reason = "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]";
        let json = expression_from(
            call("polars.element", Vec::new()),
            &["Expr.count", "Expr.struct.json_encode", "Expr.kurtosis"],
        );
        let location = at(&[
            Segment::Parameter("aggregate_function".to_owned()),
            Segment::Method(2),
        ]);
        assert_eq!(
            tables_refuse(
                &pivot(json),
                location.clone(),
                Some(TableStage::SchemaResolution),
                reason
            ),
            vec![Limit::AJsonOfANumberInAPivot]
        );
        // Where the string is no cause of the refusal, as the length of it asks none, the JSON is
        // not why Polars allows: a string of a scalar given in its place is allowed as well.
        let length = expression_from(
            call("polars.element", Vec::new()),
            &[
                "Expr.count",
                "Expr.struct.json_encode",
                "Expr.str.len_chars",
            ],
        );
        assert_eq!(
            tables_refuse(
                &pivot(length),
                at(&[
                    Segment::Parameter("aggregate_function".to_owned()),
                    Segment::Method(2)
                ]),
                Some(TableStage::SchemaResolution),
                reason
            ),
            vec![]
        );
        // Without the call, or in a select, the string is not the JSON of a numeric value.
        let without = expression_from(
            call("polars.element", Vec::new()),
            &["Expr.count", "Expr.kurtosis"],
        );
        assert_eq!(
            tables_refuse(
                &pivot(without),
                location,
                Some(TableStage::SchemaResolution),
                reason
            ),
            vec![]
        );
    }
}
