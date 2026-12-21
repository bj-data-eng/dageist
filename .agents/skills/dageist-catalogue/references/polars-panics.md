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

- **`str.zfill` wider than 65,535 characters.** Polars writes the zeros through a formatting width
  of 16 bits. In every build it panics where the padding is wider than that.
  - The engine refuses the width, because the walk cannot tell the strings that the rows hold. A
    width past 65,535 is refused for every string. This is stricter than Polars where each string
    has characters to make the padding fit.
  - The walk refuses a literal width with the rule `zfill-width-fits`. The builder refuses it again
    with a typed build error that names `length`.
  - A width from the rows is wrapped in a check where the builder makes the call. The check ends the
    run with the limit `ZfillCharacters`, which
    [`limits.rs`](../../../../crates/dageist-engine-contract/src/limits.rs) holds.
  - The module doc comment of
    [`refusals.rs`](../../../../crates/dageist-polars/src/catalog/refusals.rs) tells how the check
    works. `engine_error` in that file reads the limit back at each collect of a plan. A preview,
    the counted rows, the working rows and a column of another node all answer with the limit.
- **A `repeat` count from the rows that is null or negative.** Polars' streaming engine panics on
  such a count, and its in-memory engine refuses it with an error. `ones` and `zeros` count in the
  same way. Polars and the rule `range-is-valid` judge a literal count. The builder wraps a count
  that is no literal in a check, which
  [`refusals.rs`](../../../../crates/dageist-polars/src/catalog/refusals.rs) describes.
- **An `extend_constant` count from the rows that is null, negative or no number.** Polars'
  streaming engine panics on such a count, and its in-memory engine refuses it with an error. The
  rule `range-is-valid` judges a literal count. The builder wraps a count that is no literal in a
  check, which [`refusals.rs`](../../../../crates/dageist-polars/src/catalog/refusals.rs)
  describes.
- **A group by that counts its groups, where no key depends on the table.** The check applies where
  one key is not one value. The rule is `group-keys-depend-on-the-table`.
- **A window in a group by that reads no column of the table.** The rule is
  `group-window-reads-the-table`.

## The two rules of a group by

Polars' streaming engine sizes the groups of a group by from a column of the table. The
projection can prune the table to no column. The plan of the groups then panics or reads past the
memory that it holds. The engine does not guess from the shape of the document which group by does
this. Where it builds the group by, it asks Polars' own analysis of each key, condition of
`having` and aggregate. The analysis runs against the table that the step reads.

The functions are `key_that_panics_a_count_of_groups` and `window_resolved_without_a_column` in
[`refusals.rs`](../../../../crates/dageist-polars/src/catalog/refusals.rs).
[`execution.rs`](../../../../crates/dageist-polars/src/execution.rs) calls them when it builds the
finish of the group by. The finishes `len` and `agg` may read no column. Each other finish
aggregates every column that is no key, so it reads the table.

Each refusal is a refused step of the run. It travels as the cause `NotAllowed` from the engine
through the report of the worker to the view, as the refusal of a walk does. Its source is the
rule. Its location is the key, the condition or the aggregate that causes it.

### `group-keys-depend-on-the-table`

The rule applies to a group by that `len` finishes. A key depends on the table where it:

- reads a column or selects columns,
- reads the length of the table,
- is a window function over the rows of the table, or a rolling window,
- reads the field of a struct that no expression of its own makes.

The engine does not look into the body of an `eval`. In the body of a struct evaluation it looks
for a column or the length. Polars plans a key apart where the key is one value. The engine asks
`Expr::meta().is_scalar` against the schema of the table that the step reads. A key that Polars
cannot resolve is not one value. The rule refuses the step where no key depends on the table and
one key is not one value.

- A range, a repeat, a linear space and a connected list are not one value.
- The head, the tail, the slice and the unique values of a literal are not one value.
- A literal that is clipped or tested between bounds is not one value where a range is a bound.
- The condition of a range and the unnested value counts of a literal or of a call are not one
  value. Each value that is made of them value by value is not one value either.
- A literal, the sum of values and the largest of values are one value. The elementwise methods,
  casts and string methods of a literal are one value too, as is a condition of literals.
- A literal in a window over a literal depends on the table, as Polars reads it. The rule leaves it
  to Polars.

Polars accepts a key that reads a column. It accepts a group by that aggregates a column, a
literal or nothing, because the plan then has something to read. A window in a key or an
aggregate, where the group by reads no column, belongs to the next rule.

### `group-window-reads-the-table`

Consider a group by where no key, condition of `having` or aggregate reads a column, and one key
is not one value. Polars plans its groups from a table that it has pruned to no column. It then
sizes the rows of a window from no column.

- A window in an aggregate or in a condition reads past the memory that it holds. This happens
  where the keys make more groups than the table has rows. The process ends with a signal, a
  segmentation fault among them. Otherwise the group by gives its groups from what the memory
  holds. The result differs by build profile and from run to run.
- A key can be a window that gives one value of values that are not one value. The sum, the first
  or the largest of a range over a literal partition is such a key. Polars gives that value once
  and gives bytes of unwritten memory for the other keys. The keys change from run to run, and
  Polars gives no error.
- Four kinds of window are sized from their own height and written whole. They are the window of a
  literal, a running sum of values, a window that explodes its groups and a window that reads a
  column.

The engine builds the group by before it knows the rows of the table. The refusal therefore
applies whatever the count of groups is. It is stricter by design where the keys make as many
groups as the table has rows, or fewer. The grids name these cells. The location of the refusal is
the key, the condition or the aggregate that holds the window.

#### A window beside `polars.len`

`polars.len` is catalogued, and the check reads it as a read of the rows of the table. The rule
therefore leaves a group by whose aggregates are `polars.len` and a window. Polars ends its process
on `group_by(pl.int_range(0, 3)).agg(pl.len(), x=pl.lit(1).sum().over(pl.lit(2)))` over a table of
no rows. No grid asks `polars.len` among the aggregates of a window.

## The grids

[docs/reference/grids.md](../../../../docs/reference/grids.md) lists each grid. Each grid asks
Polars through a plan that holds none of the checks, and a `Known` line says why the engine refuses
a cell that Polars accepts. [grids.md](../../dageist-fuzz/references/grids.md) of `dageist-fuzz`
tells how such a cell is asked and judged.

| Check | Grid file |
| --- | --- |
| The width of `str.zfill` | [`zfill_width.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/zfill_width.rs) |
| The count of `repeat`, `ones` and `zeros` | [`repeat_count.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/repeat_count.rs) |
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
