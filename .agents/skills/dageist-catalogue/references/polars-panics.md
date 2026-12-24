# What Polars Panics On Of A Size Or A Count

The worker answers a panic of Polars as the failure "Polars panicked". The worker is then replaced,
and the handles that it held go stale. A document can give a size or a count on which Polars
panics. The engine refuses each such call before Polars is asked. The refusal names a part that the
view can name, and the worker stays in place.

This page lists these calls, the check of each and the place of each check. A rule statement is in
[`rules.rs`](../../../../crates/dageist-catalog/src/allowed/rules.rs). The name of a rule is a
variant of `Rule` in [`refusal.rs`](../../../../crates/dageist-engine-contract/src/refusal.rs).
[ranges-and-repeats.md](ranges-and-repeats.md) tells the panics of a range.

## The calls

The module doc comment of
[`refusals.rs`](../../../../crates/dageist-polars/src/catalog/refusals.rs) tells how the check of a
width or a count works. The doc comment of each rule holds the reason for it.

- **`str.zfill` wider than 65,535 characters.** The rule is `zfill-width-fits`. The walk cannot tell
  the strings that the rows hold, so it refuses a width past the bound for every string. A width
  from the rows ends the run with the limit `ZfillCharacters`, which
  [`limits.rs`](../../../../crates/dageist-engine-contract/src/limits.rs) holds. `engine_error`
  reads the limit back at each collect of a plan. A preview, the counted rows, the working rows and
  a column of another node all answer with it.
- **A `repeat` count from the rows that is null or negative.** `ones` and `zeros` count in the same
  way. The rule `range-is-valid` judges a literal count.
- **An `extend_constant` count from the rows that is null, negative or no number.** The rule
  `range-is-valid` judges a literal count.
- **`reshape` of no dimension, or of dimensions whose product wraps.** The rule is
  `reshape-dimensions-are-valid`. It refuses no dimension and a leading part of the dimensions
  that multiplies past 4,294,967,295, which the walk reads of the call alone.
- **`hist` of `String` bins that hold no numeric value, or of `Struct` bins.** The rule is
  `hist-bins-are-no-string-or-struct`. It refuses each expression of `bins` of these two dtypes.
- **A group by that counts its groups, where no key depends on the table.** The rule is
  `group-keys-depend-on-the-table`.
- **A window in a group by that reads no column of the table.** The rule is
  `group-window-reads-the-table`.

## The two rules of a group by

The engine does not guess from the shape of the document which group by panics. Where it builds the
group by, it asks Polars' own analysis of each key, condition of `having` and aggregate. The
analysis runs against the table that the step reads.

The functions are `key_that_panics_a_count_of_groups` and `window_resolved_without_a_column` in
[`refusals.rs`](../../../../crates/dageist-polars/src/catalog/refusals.rs).
[`execution.rs`](../../../../crates/dageist-polars/src/execution.rs) calls them when it builds the
finish of the group by. The finishes `len` and `agg` may read no column. Each other finish
aggregates every column that is no key, so it reads the table.

Each refusal is a refused step of the run. It travels as the cause `NotAllowed` from the engine
through the report of the worker to the view, as the refusal of a walk does. Its source is the
rule. Its location is the key, the condition or the aggregate that causes it. The doc comments of
`Rule::GroupKeysDependOnTheTable` and `Rule::GroupWindowReadsTheTable` in
[`refusal.rs`](../../../../crates/dageist-engine-contract/src/refusal.rs) say what each rule
refuses.

## The grids

[docs/reference/grids.md](../../../../docs/reference/grids.md) lists each grid. Each grid asks
Polars through a plan that holds none of the checks. A `Known` line says why the engine refuses a
cell that Polars accepts. The [grids reference](../../dageist-fuzz/references/grids.md) of
`dageist-fuzz` tells how such a cell is asked and judged.

| Check | Grid file |
| --- | --- |
| The width of `str.zfill` | [`zfill_width.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/zfill_width.rs) |
| The count of `repeat`, `ones` and `zeros` | [`repeat_count.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/repeat_count.rs) |
| The dimensions of `reshape` | [`shapes.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) |
| The dtype of the `bins` of `hist` | [`histograms.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) |
| The keys of a group by, beside every finish | [`group_keys.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/group_keys.rs) |
| A window in an aggregate or in `having` | [`group_window.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/group_window.rs) |
| A key that is a window | [`window_keys.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/window_keys.rs) |

The tests in [`worker_panics.rs`](../../../../crates/dageist-polars/tests/worker_panics.rs) send
each call of the list through the real worker process, except `extend_constant`. Each test holds
that the refusal is typed and that the worker keeps answering.

## Size

The width of `str.zfill` is the one limit of a call, because Polars panics past it.
[`limits.rs`](../../../../crates/dageist-engine-contract/src/limits.rs) holds it.
[Probe Polars Within A Bound](../SKILL.md#probe-polars-within-a-bound) tells what it means for a
probe.
