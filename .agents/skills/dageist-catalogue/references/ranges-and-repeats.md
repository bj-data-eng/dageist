# Ranges And Repeats

`polars.int_range`, `date_range`, `datetime_range`, `time_range`, `linear_space` and `repeat` are
top-level functions. Each gives a count of values that its arguments decide, under Polars' own
name. `polars.int_ranges`, `date_ranges`, `datetime_ranges`, `time_ranges` and `linear_spaces` give
[a range for each row](#a-range-for-each-row). This page tells how the engine counts the functions
of one range, what it refuses before Polars is asked and where it is stricter than Polars. A rule statement is in
[`rules.rs`](../../../../crates/dageist-catalog/src/allowed/rules.rs). The name of a rule is a
variant of `Rule` in [`refusal.rs`](../../../../crates/dageist-engine-contract/src/refusal.rs).

## How the calls are built

The entries are in the `Functions` family of
[`entries.rs`](../../../../crates/dageist-catalog/src/entries.rs). The builders are in
[`functions.rs`](../../../../crates/dageist-polars/src/catalog/builders/functions.rs). Each builder
follows the wrapper of the pinned Python Polars release, as the section
[Test A Change](../SKILL.md#test-a-change) of the skill requires.

- `int_range` given one bound takes it as the end, counted from 0.
- `time_range` makes each bound that it is not given of the day, from midnight to the last
  microsecond.
- `datetime_range` counts in time unit `ns` where its interval says them and it is given no unit.
- `repeat` casts its value to the dtype that it is given with a cast that is not strict.
- `polars.ones` and `polars.zeros` are `repeat` of a float 1 or 0, named `ones` or `zeros`. Their
  count is the count of `repeat`.
- `closed` says whether each end is in.
- `eager` is in the signature. A step makes a plan and not a series, so the builder refuses a step
  that sets `eager`.

An interval is a string literal that Polars parses as a
[duration string](temporal-kinds.md#the-duration-string). Python first removes its spaces and makes
it lowercase, and `range_interval` in
[interval.rs](../../../../crates/dageist-catalog/src/interval.rs) does the same for the builders,
the range question and the walk. The engine refuses an interval whose
amounts add up to more than an `i64` of nanoseconds before Polars is asked, in every build.

## `repeat_by`

`Expr.repeat_by` gives each row a list of its value, as long as the count that `by` holds for the
row. Polars casts `by` strictly to a `UInt32`, which truncates a float toward zero, and refuses a
value that does not cast. A null count gives a null list. The value and `by` broadcast to one
length, so the walk counts the call as it counts an operation of two values, and `repeat_by` has no
`Counting` entry. Polars refuses no size before it makes the lists.

- `range-is-valid` refuses a literal `by` that no `UInt32` holds, whatever the rows, on a table with
  no rows too. `repeat_count_unreadable` in
  [`counts.rs`](../../../../crates/dageist-editor/src/document/walk/counts.rs) reads it.
- The walk gives a `List` of the dtype of the value, with every part that the walk knows of it,
  which [`gathered.rs`](../../../../crates/dageist-editor/src/document/walk/gathered.rs) holds. A
  numeric literal without an explicit dtype stays dynamic in the list, so the walk gives the list
  no class there.
- The harness holds back a case whose lists can hold more than 1,000,000 values, characters or
  fields, as [`repeat_size.rs`](../../../../crates/dageist-polars/fuzz/src/repeat_size.rs) counts
  them.

## A scalar for each argument

Polars reads each bound, the number of samples, the value and the number of times as a scalar. It
must tell before execution that the argument is a scalar. It refuses the rows, a count of values
and the value that `head` takes of a scalar. Its words are "non-scalar start passed" or "must
be a scalar value". The rule `parameter-takes-one-value` says this.

The tables measure each such argument with the number 1 of its dtype, as they do the count of
`shift`. A range takes numeric values and, where Polars does, `Date`, `Datetime` and `Time`.
`repeat` takes a value of any dtype, a list, an array and a struct included. The tables measure it
with the first value of a column of that dtype where no number casts to it.

## How many values a call gives

The engine works out the count where the arguments that decide it are literals. These are an
integer literal, or a `Date`, a `Datetime` or a `Time` made of numeric literals with
`polars.date`, `polars.datetime` and `polars.time`. A column, an aggregate or any other expression
leaves the count not known. [`range.rs`](../../../../crates/dageist-polars/src/questions/range.rs)
holds the count, and the contract type is in
[`range.rs` of the contract](../../../../crates/dageist-engine-contract/src/polars/range.rs).

- `int_range` counts from `start` up to but not including `end`, by `step`. It uses integers wider
  than an `i64`. A step down counts down. A range that goes the other way from its step is empty.
  A step longer than the range gives one value.
- A step of zero is refused. A bound that the dtype cannot hold is refused too, for example 300 as
  a `UInt8`. Polars refuses such a bound of an empty range as well.
- `linear_space` and `repeat` give as many values as the number of samples or the number of times.
  A count of 0 gives none, and a negative count is refused.
- `head`, `tail`, `limit` and the length of a slice accept no negative number. Polars casts the
  length to an unsigned integer and refuses it with "unable to extract length". This is true for a
  column, a range, a repeat and a value of literals alone, as `lit(5).head(-2)` is. Offsets counted
  from the end, such as `slice(-2)`, run. The rule `range-is-valid` says this.
- Polars counts the values of `date_range`, `datetime_range` and `time_range`, and the engine asks
  it with the literal arguments. Polars decides how many months fit between two dates and which day
  ends a month. It also decides what a clock does that moves back or forward in a time zone.
- The engine asks Polars for a range of about a million values at most. For a longer range it asks
  nothing, and the count is not known.
- No column of Polars holds more than 4,294,967,295 values in the build of the engine. A range of
  more values is refused.

## Ranges that Polars panics on before it makes a value

Polars panics on these ranges in every build. The engine refuses each one from what the source of
Polars does with it, in the words of the refusal.
[`calendar_refusal`](../../../../crates/dageist-polars/src/questions/range.rs) works out the width
and the calendar from the bounds that the question reads, in the time unit of the range.

- **A range of intervals that need the calendar.** These are months, and days and weeks in a time
  zone other than UTC. Chrono `expect`s to read each value that Polars steps from the start. The
  range panics where it starts at a `Datetime` that no calendar reads, or ends at one.
- **The same range with ends wider than an `i64` of its unit.** Five centuries are such a width in
  nanoseconds. Polars sizes the range by a subtraction that wraps.
- **A range cast to a time zone other than UTC.** It panics where a bound is no `Datetime` of the
  calendar, whatever the interval is.

Where such an interval is in a time zone other than UTC, Polars steps the local time of the zone.
It reads that time from the instant and the offset through a conversion that `expect`s a
`Datetime` of the calendar. It works out the step after the last value too. Two more cases panic:

- An end that is within the longest step of the interval of the last `Datetime` of the calendar.
  The calendar runs from -262143-01-01 to 262142-12-31. The range itself can end earlier.
- A bound that is within the offset of the zone, up to a day, of either edge of the calendar.
  Its local time is outside the calendar, though its instant is inside.

The engine refuses a range of these intervals in two cases:

- The start is within a day of the first `Datetime` of the calendar.
- The end plus the longest step of the interval passes the last `Datetime`. The longest
  step of a month is 31 days and an hour. That of a week is 6 days and 25 hours, and that of a day
  is 25 hours. The engine adds a day to the longest step, which covers the offset of the zone.

The engine makes a range of an interval of hours or less, because Polars steps it in the instant.
It makes a range that starts after it ends too. Such a range has no value and takes no step.

This refusal is stricter than Polars where the clocks give a shorter step, by design. The engine
works out the margin from the longest step and not from the zone. A range is made where its end is
clear of the edge by more than the margin. The margin is 2 days and an hour for `1d`, 8 days and
an hour for `1w`, and 32 days and an hour for `1mo`.

The engine compares the end and not the last value. A range of `1w` from 12-01 to 12-28 of the last
calendar year is refused. Its last value is more than 8 days clear of the edge.

A build of Polars with debug assertions asserts on a range of days in a zone that crosses the
clocks going forward. The release build makes the range. The engine cannot tell this range from
another without asking Polars, and it does not catch the panic. A worker built with debug
assertions answers it as "Polars panicked". A worker built as the release is answers with the
range. The grid `range-counts-literals` names the cells for the builds that assert.

## A `Datetime` in time unit `ns`

Time unit `ns` cannot hold a `Datetime` from before 1677-09-21 00:12:43.145224192 or after
2262-04-11 23:47:16.854775807. Polars panics on such a value in every build. The rule
`nanosecond-moment-is-held` refuses it before Polars is asked. It applies to a bound of a range and
to a call of `polars.datetime`.

[`nanosecond_refusal`](../../../../crates/dageist-catalog/src/datetime.rs) does the arithmetic that
Polars does, and its module doc gives the reasons. The walk, the question of a range and the
builder of the call all call it. The editor therefore says the same where it offers, where it
judges and where it builds.

A part that is not an integer or float literal without an explicit dtype is refused where the call
is in time unit `ns`. The rows can hold a `Datetime` that time unit `ns` cannot hold. The tables
keep the refusal that the engine gives for such a call. They never ask Polars what it would panic
on.

The grid `datetime-constants` in
[`datetime_constants.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/datetime_constants.rs)
leaves a zone with an offset out of its axis and says why. A `Datetime` made in time unit `ns` in
such a zone is made naive and then moved by the offset. At an edge of what time unit `ns` holds,
the move wraps silently. For example, 2262-04-11 23:47:16 in New York comes out as a `Datetime` of
1677. The walk does not judge this difference in what Polars gives.

A debug build of Polars panics on the `i32` multiplication of the microseconds by 1000. The release
build wraps the product. The grid names that difference for the builds that panic.

## What the engine cannot refuse

The rows can decide a panic. A value of a row near the limits of chrono can panic Polars. These
limits are the years -262143 to 262142. Polars reads the local time of the value and steps it, as
it does for a range. The same conversion `expect`s a `Datetime` that chrono reads.

In the pinned release of Python Polars, `dt.round` with the interval `1mo` panics on 262142-12-31
in New York. At that value `dt.offset_by` gives a typed error.

No check of the document can close this case, because the value is data and the document holds no
data. A column read from a source with such a `Datetime` makes Polars panic. The worker answers
"Polars panicked", and the view reports that failure. The grids hold what is told apart before the
rows: the amounts, the intervals and the literal bounds.

## What `range-is-valid` refuses

The rule refuses what no arguments make a range of, with Polars' words where Polars says it. The
forms are these. The statement of the rule in `rules.rs` holds a shorter list.

- a step of zero,
- a bound that the dtype does not hold,
- an interval that is no duration, or that is not whole days for a `Date`,
- an interval with a unit of days, weeks, months or years for a `Time`,
- an interval shorter than the time unit that it is counted in,
- bounds that are no `Date`, `Datetime` or `Time`,
- a `Date` that is no day of a calendar,
- a local time that does not exist or is ambiguous in its time zone,
- a negative number of samples or times,
- a number of values that `extend_constant` adds that Polars cannot cast to a `UInt64`,
- a literal `by` of `repeat_by` that Polars cannot cast to a `UInt32`,
- a `bin_count` of `hist` that is negative or past 4,294,967,295,
- bounds of a linear space whose dtypes have no supertype.

The rule `moments-share-a-zone` refuses two `Datetime` values in different time zones.

## Where the editor is stricter than Polars

- An interval of zero or a negative interval is refused whatever the bounds are. Where the end is
  before the start, Polars gives no values. Where the end is after the start, Polars refuses the
  interval. The editor is strict where the data decide.
- A range for each row whose bound is null gives a null row in Polars, also where its interval is
  zero, negative or finer than the `time_unit` given, and the editor refuses such an interval there
  too. An interval that the function does not take, such as `1h` in `date_ranges` or `1d` in
  `time_ranges`, Polars refuses whatever the bounds.
- A count of exactly one beside the rows is refused. The same is true of a count of one beside an
  operand, a fill, an exponent or a share. The rules `values-meet-in-count` and
  `parameter-takes-one-value` say this of every count. Polars' streaming engine, which a step runs
  on, broadcasts such a count. Polars' in-memory engine refuses it. Two tests in
  [`ranges.rs`](../../../../crates/dageist-polars/fuzz/tests/document/ranges.rs) pin the cases:
  `a_count_of_exactly_one_beside_the_rows_is_refused_though_the_engine_that_runs_steps_takes_it` and
  `a_count_of_exactly_one_is_refused_as_every_argument_that_polars_broadcasts_it_to`.

The editor does not know what the rows hold. Execution refuses three cases. A bound can hold a
null. A string can be given as the number of samples. A `Time` can be made of a negative number.

## A range beside other calls

A range is a count and not a scalar. The rule `window-input-is-not-counted` refuses it in a
window. [The table of counts](counts-of-values.md) says where a join key or a sort key accepts it.
`Expr.item` has no entry, and
[`left_out.rs`](../../../../crates/dageist-catalog/src/left_out.rs) gives the reason.

## A range for each row

A function that gives a range for each row is elementwise. It gives one `List` for each row, or one
`Array` for `linear_spaces` with `as_array`, and it broadcasts its arguments as `concat_list` does.
It is not a function of `Counting::TheArguments`, and the walk asks for no count.

- The walk refuses the literal arguments that the function of one range refuses whatever the rows:
  a step of zero, a dtype that is no integer, a negative `num_samples`, an interval and a calendar
  that Polars refuses or panics on. `refused_for_each_row` in
  [ranges.rs](../../../../crates/dageist-editor/src/document/ranges.rs) asks the range question with
  `for_each_row`, so that no count is asked of a null bound or of a `Time` outside one day, which
  give a null row. An interval that the walk refuses is refused beside a null bound too.
- The walk refuses a `Struct` given to `time_ranges` by `time-range-bound-is-no-struct`, because
  Polars panics on it.
- With `as_array`, `num_samples` is an integer literal (`array-width-is-a-literal`) of any integer
  dtype but `UInt128`, which is the width of the `Array`.
- A negative `num_samples` literal without a dtype is refused as a negative count. The range
  question gets no value of a literal with a dtype
  ([#129](https://github.com/bj-data-eng/dageist/issues/129)), so it refuses no negative count for
  it: without `as_array` the walk allows it. With `as_array` the width rule reads the value and
  refuses a negative one by `array-width-is-a-literal`.
- `int_ranges` gives a null for a value that its `dtype` does not hold, and the walk allows it.
- The walk gives the dtype of the lists in full where it follows the time unit, the time zone and
  the width, and the class alone otherwise.

Polars makes every list it is told to and refuses no size first. The harness works out the size of
each case before it asks Polars, and holds a case that it cannot bound:
[range_size.rs](../../../../crates/dageist-polars/fuzz/src/range_size.rs) holds the rule. A campaign
draws these functions only where its focus names them. The product adds no limit of its own.

A `num_samples` that is a temporal value is read by Polars as its physical value, so a `Datetime`
asks for about as many samples as the time units since 1970. The walk allows it, as it does for
`linear_space`.

## The grids

[docs/reference/grids.md](../../../../docs/reference/grids.md) lists each grid. These files hold
ranges and repeats:

| File | What it asks |
| --- | --- |
| [`ranges.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | The range functions and `repeat`, in every context |
| [`range_counts.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/range_counts.rs) | The count of a range of `Date`, `Datetime` or `Time` values between literal bounds |
| [`datetime_constants.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/datetime_constants.rs) | A `Datetime` that `polars.datetime` makes, alone and as a bound |
| [`repeat_count.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/repeat_count.rs) | The count of `repeat`, from a literal and from the rows |
| [`lengths.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | The count of `extend_constant` and two other methods |
| [`ranges_for_each_row.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | The ranges for each row, over the dtypes and forms of their arguments, their options and every context |
| [`range_intervals.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/range_intervals.rs) | The spellings of an interval that Python takes |
| [`range_bounds.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/range_bounds.rs) | The bounds of a linear space in every time unit and time zone |
