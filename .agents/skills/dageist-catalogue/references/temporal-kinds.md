# Temporal Kinds

Four parts of the catalogue concern a temporal value. They are the time zone kind, the duration
string, the parts of a `Datetime` and the functions that make one. This reference names the source
file that holds each fact. It also states the facts that sit between files.
[add-entries.md](add-entries.md) tells how to add any entry.
[The catalogue reference](../../../../docs/reference/catalogue.md#temporal) lists the entries of the
`dt` namespace.

## The Time Zone Kind

`Kind::TimeZone` holds a time zone as a string literal. Six parameters have this kind. The test
`only_the_zone_of_a_call_that_localizes_converts_or_makes_a_datetime_is_a_time_zone` in
[timezones.rs](../../../../crates/dageist-catalog/src/tests/timezones.rs) lists them. The mark
`takes_no_time_zone` lets a parameter take `None`, and the call then gives a naive `Datetime`.

### How A String Becomes A Time Zone

The module comment of
[timezone.rs](../../../../crates/dageist-engine-contract/src/timezone.rs) holds the spellings that
`resolve_time_zone` reads, the `TimeZonePolicy` and the reason of a refusal. The walk uses this
function, and the editor takes the policy from the engine that it asks.

The adapter builds a call with `check_time_zone` in
[timezone.rs](../../../../crates/dageist-polars/src/catalog/timezone.rs). It refuses an invalid
string at the parameter with `BuildError::NotATimeZone`. The grids in
[timezone.rs](../../../../crates/dageist-polars/fuzz/tests/grids/timezone.rs) compare the resolution
of the walk with the parser of Polars on every database name, on misspellings and on offsets.

### The Rule `time-zone-is-valid`

The walk refuses an invalid string at the parameter, whatever follows the call. The rule also
refuses `*` as the zone of `str.to_datetime` where `format` lacks an offset directive, such as `%z`.
The statement of `Rule::TimeZoneIsValid` in
[rules.rs](../../../../crates/dageist-catalog/src/allowed/rules.rs) gives the reason. The walk
accepts `*` for every other call, and `resolve_time_zone` gives it as a separate spelling.

### What A Call With A Time Zone Gives

A call that is given a time zone gives a `Datetime` in that zone. A call given none gives a naive
`Datetime`. The tables measured these calls with the zone `UTC`. They say that a `Datetime` is
given and name no zone.
[judge.rs](../../../../crates/dageist-editor/src/allowed/offers/judge.rs) adds the zone to the dtype.
For the empty string, `replace_time_zone` gives a naive `Datetime` and
`convert_time_zone` gives `UTC`. If a parameter can be `None`, its call gives no dtype before the
walk knows the zone.

The parameters `ambiguous` and `non_existent` of `replace_time_zone` take words that Polars
defines. The tables measured them with a zone that has no gap and no repeat, so they say only that
Polars takes the words. Polars refuses at execution a local time that its word refuses.

### Two Time Zones In One Operation

Polars finds no supertype of a `Datetime` in one zone and a `Datetime` in another. The rule
`moments-share-a-zone` refuses an operand that is in another zone than the other value. The
tables measured `UTC` and no zone, so they cannot say this. The walk follows the zone of a
`Datetime` along its expression and compares the zones where one call combines two values.

- The doc comment of `Rule::MomentsShareAZone` in
  [refusal.rs](../../../../crates/dageist-engine-contract/src/refusal.rs) lists the operations.
- `zone_clash` in [time.rs](../../../../crates/dageist-editor/src/document/walk/time.rs) judges the
  parameters of a method by their `Role` and by `shares_a_dtype_with`. A parameter with another
  role, such as the `Bound` of `clip`, is outside the rule.
- `coerces_to_supertype` in
  [table.rs](../../../../crates/dageist-catalog/src/allowed/table.rs) lists the functions that
  gather expressions, such as `min_horizontal` and `coalesce`.
- `condition_zone_clash` judges the values of a condition, and `bounds_clash` judges the bounds
  of a range.
- A condition with one naive value and one time-zone-aware value is allowed by the walk. The tables
  hold no condition and give no verdict on it.

## The Parts Of A Temporal Value

The family `Temporal` holds the methods of the `dt` namespace. The constants at the start of
[entries.rs](../../../../crates/dageist-catalog/src/entries.rs) say which dtypes each method takes,
such as `DATE_PART`, `TIME_PART` and `EPOCH_COUNTABLE`. Three groups of facts sit elsewhere.

- `dt.replace` sets the parts that it is given and keeps the others. Its parameters hold
  `broadcasts_in_a_window` as false, and the doc comment of `not_broadcasting_in_a_window` in
  [lib.rs](../../../../crates/dageist-catalog/src/lib.rs) gives the reason. The rule
  `window-input-is-not-widened` refuses the window, and the walk follows the widened value in
  [forms.rs](../../../../crates/dageist-editor/src/document/walk/forms.rs).
- `strftime` and `to_string` write a `Datetime` with a format string. Polars refuses at execution
  a format that the dtype cannot write. The tables measured `iso`, so a limit of
  [limits.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/limits.rs) holds this case.
- Polars refuses at execution a value that no calendar has, such as a month of 13. The tables
  measured the values of one column, so a limit holds this case. A Boolean is a valid part, and the
  rows decide whether a row of `False` is a value of a calendar.

## Functions That Make A Temporal Value

`polars.date`, `polars.time`, `polars.datetime`, `polars.duration` and `polars.from_epoch` are
roots of an expression in the family `Functions`. Each builder in
[functions.rs](../../../../crates/dageist-polars/src/catalog/builders/functions.rs) says how
Python builds the call.

- The tables hold these functions with no receiver.
- `made_dtype` in [time.rs](../../../../crates/dageist-editor/src/document/walk/time.rs) gives the
  dtype from the time unit and the time zone of the call.
- A call gives a scalar where each argument is a scalar. It gives a value for each row where
  one argument is not. The test
  `what_a_function_gives_is_a_scalar_of_a_scalar_parts_and_a_value_for_each_row_of_a_column` in
  [temporals_walked.rs](../../../../crates/dageist-editor/tests/document/temporals_walked.rs) holds
  this.
- `polars.from_epoch` reads its count by the `time_unit`. The tables measured its options on each
  dtype of its column. A count in seconds or milliseconds is multiplied by a value of `Int64`.
  Polars refuses this for a `Date` or a `Datetime` column.
  The option table of
  [`polars.from_epoch`](../../../../api/catalogue/options/polars.from_epoch.txt) holds the measured
  cases.
- The grid
  [datetime_constants.rs](../../../../crates/dageist-polars/fuzz/tests/grids/datetime_constants.rs)
  holds the `Datetime` literals that `polars.datetime` makes in each time unit, and the dates that a
  `Datetime` in nanoseconds cannot hold.
- Polars folds a `Datetime` or a `Duration` of numeric literals into a literal and names it by an
  alias. The rule `folded-function-is-no-join-key` refuses such a call as a join key or in a
  predicate of `join_where`.
  [output_names.rs](../../../../crates/dageist-editor/src/document/walk/output_names.rs) says how
  the walk names these calls.

## Counting Between Two Temporal Values

`polars.date_diff` counts the boundaries of a unit from `start` to `end`. Polars gives `Int64` at
schema resolution for each pair of dtypes, and it refuses a pair at execution. The rule
`date-diff-takes-dates-or-times` holds the pairs and the units. `moments-share-a-zone` refuses two
`Datetime` values of two time zones, or a naive value beside a time-zone-aware one. Polars reads a
`Date` beside a time-zone-aware `Datetime` as midnight UTC. The grids
[date_diff.rs](../../../../crates/dageist-polars/fuzz/tests/grids/date_diff.rs) hold the function.

## The Duration String

The methods `dt.offset_by`, `dt.truncate` and `dt.round` take a duration string as an expression,
such as `1mo` or `2d12h`. The expression can be a column of strings, so the parameter has no kind of
its own. The parameter `by` of `dt.offset_by` and the parameter `every` of the other two have
`holding_a_duration_string`. This mark gives the `DurationUse`, which names the method that reads
the string. The window of a method with `_by` and the half-life of `ewm_mean_by` have the kind
`Kind::Duration` and the same mark.

The engine holds no parser of duration strings. `check_duration` in
[duration.rs](../../../../crates/dageist-polars/src/catalog/duration.rs) executes the method on one
value and gives the reason of Polars. Its module comment tells which strings the engine refuses
before it asks Polars. These strings are an amount that overflows and a round by a length of zero.

- A literal that Polars refuses is refused at the parameter. The rule `duration-is-valid` refuses
  it in the walk, whatever follows the call.
- The question uses the dtype of the value before the method, because Polars refuses some strings
  for one dtype. The walk follows the time unit and the zone along the expression to give the
  dtype. `check_duration` and `any_datetime` in
  [duration.rs](../../../../crates/dageist-polars/src/catalog/duration.rs) hold the cases.
- The walk refuses a round by an `every` that is a column or a made string, because the rows can
  hold a length of zero. `rounding_by_zero` in the same file holds the literal case. A truncation or
  a move by a literal length of zero runs, so the engine does not refuse it before it asks Polars.
  A `Datetime` in a zone other than UTC is asked of Polars, which refuses a length of zero in its
  own words.
- A duration that is a column is parsed by Polars at execution, row by row. The walk does not read
  it.
- The window of a method with `_by` follows its key. `DurationUse::Window` and
  `DurationUse::HalfLife` in
  [duration.rs](../../../../crates/dageist-engine-contract/src/polars/duration.rs) say what the key
  decides.

The grids [durations.rs](../../../../crates/dageist-polars/fuzz/tests/grids/durations.rs),
[round_every.rs](../../../../crates/dageist-polars/fuzz/tests/grids/round_every.rs) and
[round_receivers.rs](../../../../crates/dageist-polars/fuzz/tests/grids/round_receivers.rs) hold
these rules.
