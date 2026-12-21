# The Step That Groups

`LazyFrame.group_by` gives a `LazyGroupBy`, not a table. A step that groups is therefore a sequence
of calls, as Python Polars writes it:

1. `group_by`, which begins the step.
2. At most one `having`.
3. Exactly one call that finishes the grouping: `agg`, a shortcut such as `sum` or `len`, `head`
   or `tail`.

`map_groups` is not in the catalogue, because it takes a Python function. The calls keep Polars'
names, parameters and defaults. `maintain_order` keeps Polars' default of false.

## Where Each Fact Is

| Fact | Owner |
| --- | --- |
| The calls, their parameters and defaults | the entries `LazyFrame.group_by` and `LazyGroupBy.*` in [entries.rs](../../../../crates/dageist-catalog/src/entries.rs) |
| Which call may follow which | `GroupStage` in [call.rs](../../../../crates/dageist-catalog/src/call.rs) |
| The step as a model, and the refusal of a call out of order | `Step::with_methods` in [model.rs](../../../../crates/dageist-editor/src/document/model.rs) |
| The text form of the step | [write.rs](../../../../crates/dageist-editor/src/document/write.rs), which writes `methods` only for a step that groups |
| The location of a call, and the three edits of the calls | [groups.rs](../../../../crates/dageist-editor/src/document/edit/groups.rs) |
| What a new step and a new call start with | `start_method` in [starting.rs](../../../../crates/dageist-editor/src/catalog/starting.rs) |
| The builders of the calls | `Build::Grouping`, `Build::GroupedMethod` and `Build::GroupedEnd` in [builders.rs](../../../../crates/dageist-polars/src/catalog/builders.rs) |
| The contexts of the keys, the aggregations and the predicates | `Outer::GroupKey`, `Outer::Aggregate` and `Outer::Having` in [context.rs](../../../../crates/dageist-catalog/src/allowed/context.rs) |
| The rules of a group by | the `Rule` variants of [refusal.rs](../../../../crates/dageist-engine-contract/src/refusal.rs) that name a group, a `having` or a kept order, and their statements in [rules.rs](../../../../crates/dageist-catalog/src/allowed/rules.rs) |
| The walk of a step that groups | `grouping` and `shortcut_columns` in [steps.rs](../../../../crates/dageist-editor/src/document/walk/steps.rs) |
| The dtype that the report gives inside a group | `traced` in [execution.rs](../../../../crates/dageist-polars/src/execution.rs) |
| The grids that hold the step to Polars | [group.rs](../../../../crates/dageist-polars/fuzz/tests/grids/group.rs), [group_keys.rs](../../../../crates/dageist-polars/fuzz/tests/grids/group_keys.rs), [group_window.rs](../../../../crates/dageist-polars/fuzz/tests/grids/group_window.rs) |
| The limits of a campaign that draws the step | `AGroupAggregate` and its neighbours in [limits.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/limits.rs) |

## The Aggregation Context

An aggregation and a predicate of a `having` stand on the rows of each group. An expression there
stands as Polars evaluates it in a group by, not as it does in a select.

- An expression that aggregates, such as `col("a").sum()` or `len()`, gives one value for each
  group.
- Any other expression, such as `col("a") + 1`, gives the values of the group, as a `List` for
  each group. The report of the step gives this dtype, and the hint of `agg` in
  [en.toml](../../../../crates/dageist-editor/src/catalog/en.toml) says so.
- The walk follows the same result lengths as it does in a select: one value, or as many values
  as the rows. The lines of the tables for the contexts `aggregate` and `having` say what Polars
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

## Facts That Other References Hold

- [add-entries.md](add-entries.md) tells which builder and which family a new call of a group by
  needs.
- The rest of a campaign that draws the step is in
  [the campaigns reference](../../dageist-fuzz/references/campaigns.md).
