# The Step That Groups

`LazyFrame.group_by`, `rolling` and `group_by_dynamic` give a `LazyGroupBy`, not a table. A step
that groups is therefore a sequence of calls, as Python Polars writes it:

1. The call that groups, `group_by`, `rolling` or `group_by_dynamic`, which begins the step.
2. At most one `having`.
3. Exactly one call that finishes the grouping: `agg`, a shortcut such as `sum` or `len`, `head`
   or `tail`.

`map_groups` is not in the catalogue, because it takes a Python function. The calls keep Polars'
names, parameters and defaults. `maintain_order` keeps Polars' default of false.

## Where Each Fact Is

| Fact | Owner |
| --- | --- |
| The calls, their parameters and defaults | the entries `LazyFrame.group_by`, `LazyFrame.rolling`, `LazyFrame.group_by_dynamic` and `LazyGroupBy.*` in [entries.rs](../../../../crates/dageist-catalog/src/entries.rs) |
| The parameters that hold the keys and the index of a window grouping | `Grouper` in [lib.rs](../../../../crates/dageist-catalog/src/lib.rs) |
| Which call may follow which | `GroupStage` in [call.rs](../../../../crates/dageist-catalog/src/call.rs) |
| The step as a model, and the refusal of a call out of order | `Step::with_methods` in [model.rs](../../../../crates/dageist-editor/src/document/model.rs) |
| The text form of the step | [write.rs](../../../../crates/dageist-editor/src/document/write.rs), which writes `methods` only for a step that groups |
| The location of a call, and the three edits of the calls | [groups.rs](../../../../crates/dageist-editor/src/document/edit/groups.rs) |
| What a new step and a new call start with | `start_method` in [starting.rs](../../../../crates/dageist-editor/src/catalog/starting.rs) |
| The builders of the calls | `Build::Grouping`, `Build::GroupedMethod` and `Build::GroupedEnd` in [builders.rs](../../../../crates/dageist-polars/src/catalog/builders.rs) |
| The contexts of the keys, the aggregations and the predicates | `Outer::GroupKey`, `Outer::Aggregate` and `Outer::Having` in [context.rs](../../../../crates/dageist-catalog/src/allowed/context.rs) |
| The rules of a group by | the `Rule` variants of [refusal.rs](../../../../crates/dageist-engine-contract/src/refusal.rs) that name a group, a `having` or a kept order, and their statements in [rules.rs](../../../../crates/dageist-catalog/src/allowed/rules.rs) |
| The walk of a step that groups | `grouping` and `shortcut_columns` in [steps.rs](../../../../crates/dageist-editor/src/document/walk/steps.rs), and the index, the durations and the keys of a window grouping in [windows.rs](../../../../crates/dageist-editor/src/document/walk/windows.rs) |
| The dtype that the report gives inside a group | `traced` in [execution.rs](../../../../crates/dageist-polars/src/execution.rs) |
| The grids that hold the step to Polars | [group.rs](../../../../crates/dageist-polars/fuzz/tests/grids/group.rs), [group_keys.rs](../../../../crates/dageist-polars/fuzz/tests/grids/group_keys.rs), [group_window.rs](../../../../crates/dageist-polars/fuzz/tests/grids/group_window.rs), [windows.rs](../../../../crates/dageist-polars/fuzz/tests/grids/windows.rs) |
| The limits of a campaign that draws the step | `AGroupAggregate` and its neighbours in [limits.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/limits.rs) |

## The Aggregation Context

An aggregation and a predicate of a `having` stand on the rows of each group. An expression there
stands as Polars evaluates it in a group by, not as it does in a select.

- An expression that aggregates, such as `col("a").sum()` or `len()`, gives one value for each
  group.
- Any other expression, such as `col("a") + 1`, gives the values of the group, as a `List` for
  each group. The report of the step gives this dtype, and the hint of `agg` in
  [en.toml](../../../../crates/dageist-editor/src/catalog/en.toml) says so.
- The walk follows the same result lengths as it does in a select: a scalar, or one value
  per row. The lines of the tables for the contexts `aggregate` and `having` say what Polars
  accepts there.
- Polars resolves the report of an expression in these contexts in a group by of the step's own
  keys. The report therefore says what the group gives for every call.

A predicate of a `having` gives one value for each group, which Polars casts to a `Boolean` to
keep the group or not. The rules `having-gives-one-value` and `having-casts-to-boolean` hold this.
A condition that stands as the predicate gives its branches as the predicate, so the walk judges
each branch as a predicate.

The keys of a group by stand as the items of a `select` do. A key can take some of the values, or
drop nulls or NaNs. Then the arguments or the data decide its count, and Polars refuses it beside
a key of another length.

Where `maintain_order` keeps the order of the groups, the rule `kept-order-needs-keys-of-the-rows`
refuses such a key even when it is the only key. Polars fails at execution, except when the count
happens to be one or the number of rows. The rule is stricter than Polars by design.

A group by of zero keys is one group, which Polars evaluates as a select. There it accepts a
window key of any kind, and a literal beside the values of the group. The rules for these two
hold for a step that has a key. `has_no_key` in
[output_names.rs](../../../../crates/dageist-editor/src/document/walk/output_names.rs) tells the
two cases apart.

A shortcut aggregates every column that is not a key, as Python's `all()` does. The walk asks the
tables about the method that the shortcut stands for, for each such column, with the options
that the shortcut was given. Where Polars refuses the method for one column, the walk refuses
the shortcut in the words of the method. Where a key's name is not known, the walk reports that the columns of the shortcut are
not known.

## Window Groupings

`rolling` makes one window for each row over its `index_column`. `group_by_dynamic` makes a window
at each `every`, and no window is empty. The calls after aggregate each window. Their keys are
those of `group_by`, which stand in the context of the keys of a group by.

- A window grouping has the aggregation context of a grouping with keys, whatever its keys are:
  `has_no_key` is false for it. Polars' two engines differ where it has no key: the streaming
  engine takes a literal beside the values of a window where the in-memory engine refuses it.
- Each key gives one value for each row, as Polars does not broadcast these keys. It takes the
  rows of the table in the order of the keys and compares no numbers, so that a longer key can
  make it read outside the table.
- The engine holds each key to the rows where it executes the step: a check in the plan
  (`one_value_per_row` in
  [refusals.rs](../../../../crates/dageist-polars/src/catalog/refusals.rs)) refuses another number
  of values before Polars takes a row. A preview, a count and a run execute it. A key keeps its
  planned dtype, one with an unknown part such as `List(Unknown)` too.
- An error of a key, of the grouping or of a later step names nothing of the check
  (`without_checks`). In the plan that Polars writes into an error, a key that is a binary
  expression can have one more pair of brackets. The check is built once, so that Polars computes
  a grouping one time where a plan reads it twice.
- The walk refuses a key that it takes to give one value or a count of values.
- A key that holds a call on, or with, a value of no known dtype, or a condition whose values are
  `Struct`s of other fields, is left to the engine's check, and no length or count in it refuses
  anything (`find_untold_keys` in
  [windows.rs](../../../../crates/dageist-editor/src/document/walk/windows.rs)). A column is no
  such call, nor is a function that reads a column by its name, such as `pl.first("c")`. A
  constraint on a column of no known dtype is a use of such a value.
- `*` and a pattern in `agg` and `having` leave out the index column, as they leave out the keys.
  `first`, `last` and `nth` take it.
- The columns of the result are the keys, the bounds of `include_boundaries`, the index column and
  the aggregations. The walk refuses
  a name that two of them would have, since the streaming engine of a release build gives a table
  of two columns of one name, with no error, where the plan has no key.
- A duration of a window is asked of Polars on one row (`check_window` in
  [duration.rs](../../../../crates/dageist-polars/src/catalog/duration.rs)). The question on `every`
  carries whether `start_by` is `window`. The engine refuses by itself a zero `every` and a negative
  `period` of `group_by_dynamic`, on which Polars panics, does not end or gives no window, a part
  below one time unit of the index, which Polars drops, and `i` beside another unit, which Polars
  reads as nanoseconds.
- The walk refuses a weekday `start_by` beside an integer index.
- Polars can give wrong windows for an unsorted index, and raise no error. This happens where the
  step has no `group_by` keys. The streaming engine of `group_by_dynamic` skips the check of the
  order. The in-memory engine trusts a `set_sorted` that claims an ascending order, for `rolling`
  too. With keys, both engines refuse an index that is not sorted within a group.
- In a key of a window grouping, a condition whose predicates and values are each a scalar is a
  scalar, with or without `otherwise`. The walk refuses it unless the key is left to the engine,
  as above.
- A constraint compares a column with its value. A condition that holds one is not such a
  condition: its predicate gives one value for each row.
- A condition whose values are one expression is there as long as its predicate, as Polars keeps
  the predicate.
- `head` and `tail` fail on a table with rows: Polars explodes the index column. The walk allows
  them, and a `Known` line of the grid names the cells.
- Polars makes the windows of a grouping before it refuses anything, so the harness counts them
  before it asks ([window_size.rs](../../../../crates/dageist-polars/fuzz/src/window_size.rs)).

## Facts That Other References Hold

- [add-entries.md](add-entries.md) tells which builder and which family a new call of a group by
  needs.
- The rest of a campaign that draws the step is in
  [the campaigns reference](../../dageist-fuzz/references/campaigns.md).
