---
name: dageist-fuzz
description: Build, run and judge the grids and campaigns that hold the dageist engine to Polars, on the dageist-fuzz framework. The skill covers axes, cells, the judge, Known lines, tallies and campaign limits. Use for all work on grids and campaigns, and for each brief that writes or reviews one of them.
---

# Dageist Fuzz

The `dageist-fuzz` framework owns the generic mechanics of a grid: axes, cells,
judging on threads, `Known` lines and the tally. `dageist-polars-fuzz` uses
this framework to build the grids and the campaign that hold the engine to
Polars. For these, it builds the asker, the judge, the world, the literals, the
contexts and the axes from the catalogue. `dageist-catalogue` says when a grid
is the evidence for a change. This skill says how to build, run and judge grids
and campaigns.

The references of this skill hold the procedures and the commands:

- [grids.md](references/grids.md): how to hold a rule to Polars with a grid,
  how to write one, and the sizes that the harness asks.
- [campaigns.md](references/campaigns.md): the campaign target, its fixed
  seed, focused campaigns, kept cases and limits.
- [worker-parity.md](references/worker-parity.md): how to hold a grid to the
  real worker.
- [how-a-case-is-judged.md](references/how-a-case-is-judged.md): what the
  campaign target concludes from a case, the order in which it judges a
  difference and the outcomes of a run.
- [framework.md](references/framework.md): how to check the framework itself.

## Build A Grid

- Cross every class of the world. This includes `List` and `Array`. A rule can
  treat the classes of one dtype group differently, such as `Int8` and
  `Int64`. In that case, a quick run keeps one of each with `one_of_each` and
  the rule's own kind. The thinning says so.
- The framework gives no literal of a nested class. For this reason, give a
  `List` or `Array` receiver the literals of the class of its inner dtype
  (`literals::one_of(inner.class())`).
- Cross every form of a parameter that holds an expression. Three forms come
  from a column: the column, a scalar of it and its first row. The other three
  are a literal, a null with an explicit dtype and a literal without an
  explicit dtype. If a null row or a table with no rows changes what Polars
  says, cross the first row.
- Cross each Boolean parameter and each option of a call with every class that
  the grid of the pairs crosses. A quick run keeps all of these classes,
  because an option can change the dtypes that the call takes. If a grid
  crosses fewer classes, its axis names the leave-out. This leave-out is true
  for every option.
- If a rule reads the edges of a bound, a quick run keeps the value on each
  side of each edge. Examples are `0`, `-1` and `2^32`. A positional thin
  (`of_run(.., n)`) does not keep these values. Group the axis values by what
  the rule reads, as `sign_and_dtype_of_integer` does.
- A grid can hold a dtype in full. In that case, a quick run keeps one choice
  of each time unit, time zone and precision that the walk claims. These
  choices come from the grid's own unthinned axis, because
  `World::columns_of_run` keeps one column for each dtype group. A grid that
  holds a time-zone claim crosses a time zone other than UTC.
- Every branch that the code tells apart has a cell. This includes the default
  arm. If a quick scale thins an axis, the scale keeps one of each branch. Show
  this with a mutation of each. Remove each branch that no cell or test can
  reach. The one exception is an input check at a boundary that outside
  callers can reach.
- Give each axis only to the choices that the other axes can take. The tally
  of a grid can show many cells that are set aside or unbuildable. In that
  case, split the grid by what each choice applies to. A `Known` line does not
  hide these cells.
- Name the leave-outs of a grid on its axes, in the commit that first builds
  these axes. Each leave-out that the module doc lists is also a `.leave_out`
  on its axis. The doc of each axis says what it crosses, and only that.
- A shared axis carries only the leave-outs that are true for every grid that
  uses it. If you change such an axis, check each of these grids.
- An axis built from the framework can replace a hand-made axis. If the new
  cells then lose something that the old cells held, the new axis names what is
  missing. The axis also says why no judged coverage is lost.
- Give each grid a unique name. The tally is written as `<name>.json`, so a
  second grid of the same name overwrites the first tally.
- Some grids name entries in lists, such as the calls that a `Known` line
  covers or the calls that a grid writes. For a new entry, find the entries
  that are built like it. Search the grids for lists that name these entries.
  Add the new entry to each of these lists whose reason holds for it.

## Ask Polars

- A grid asks Polars only through `Question::judge` or `panics::watch`. This
  rule makes a panic the outcome of a cell, and it makes a broken Polars stop
  the run.
- If a panic or a refusal differs by Polars engine, the grid has an axis of
  Polars engines. Ask each Polars engine of this axis with `Question::on`. The
  `Known` lines of the grid name the Polars engine. A grid of a step on a table
  asks each Polars engine. It uses `Question::on` for the step and
  `ask::collect_on` for the select after the step.
- Some parameters read a value written alone differently from `pl.lit` of that
  value. Examples are `value` of `fill_null` and `subset` of `unique`. For
  each of them, the grid builds the bare form as Python does. A bare form that
  the text form cannot write yet cites
  [#408](https://github.com/bj-data-eng/dageist/issues/408).
- Give the items of one select different output names. If a name repeats,
  Polars refuses the step for that reason. The cell then shows only this
  refusal.
- Some entries have an argument that sets the length of a column. Before you ask
  Polars, read the size from the document, in the context that the entry stands
  in. [The guards](references/grids.md#ask-polars-only-a-size-you-have-counted)
  name each one. Hold back a case past the bound, so that it
  gets no plan, schema or rows. Test the guard with a size past the bound, a
  size at the bound and a size that it cannot read. `dageist-catalogue` holds
  the rule for any probe.

## Hold Dtypes

- Compare each dtype that the walk gives with what Polars plans in grid cells.
  Compare each dtype that a later call receives in the same way. For this
  comparison, use `Question::with_dtypes` or a grid of the calls that follow
  the entry. Value tests do not replace this comparison. If Polars resolves
  the schema and then refuses or panics at execution, compare the dtypes too
  (`Question::with_dtypes_beyond_the_rows`).
- If the walk claims more than the class, the grid compares the full dtype with
  the dtype that Polars resolves. The full dtype includes its time unit, time
  zone, width and precision. The functions for this comparison are
  `exact_root_dtype_difference`, `exact_method_dtype_difference` and
  `exact_end_dtype_difference` in `judge.rs`.
- A grid holds stored `List` and `Array` columns. It also holds lists and
  arrays built from expressions.
- If the walk stops without an answer, it records `not_known` words. If a grid
  can reach that step, its question has `.cannot_tell(...)`, which counts and
  names the cells where the walk stops. A mutation that removes the stop shows
  this.

  A cell where the walk cannot tell and Polars refuses is an agreement. Such a
  cell takes no `Known` line. If the refusal of Polars is intended, the walk
  refuses the cell by a rule. Until the walk has this rule, the report names
  the gap for the issue that owns it.

## Known Lines And Reasons

- A `Known` line names its cells by the axes that its reason refers to. Its
  pattern names each table, class and form in that reason. The pattern does not
  rely on Polars' behaviour to stay narrow. Words from `.saying` narrow a line
  by what was said. A line always has a scope in addition to these words. In a
  generic grid, each new method gets lines whose pattern names it.
- A pattern that matches two axes by `contains_one_of` also matches the
  reverse order and every pair of the same kind. Scope it with `is`, `one_of`
  or `has_one_of`. As an alternative, name each pair that it matches.
- A reason says what each form in its cells is, what the walk and Polars do
  there, and why they differ. Check the walk's side against its source.
  Check Polars' side with a probe of the cell's own expression. Build each
  literal there as the document builds it. If a reason comes from another
  grid's line, check it again. Split a line whose reason differs by value.
- Check a reason and a comment on an axis against every cell of their own
  grid.
- A reason, a leave-out or a comment can say that no grid crosses something,
  or that every row or choice holds something. Check such a claim against
  every choice of every axis that it refers to. Do this on its own grid and on
  each grid that it names. One cell makes the claim false. Say what the axis
  holds or lacks.
- A reason or a comment names the condition where it is true, such as the
  Polars engine, the context, the literal's form or the data. If its list is
  not complete, it says "such as". It states no count that another grid or
  round can move. In a comment, name only the dtypes that the axis holds.
  Before you describe the refused cells of a grid, count them by cause from its
  tally.
- A sentence on what Polars takes or refuses names the context in which it is
  true, such as a `select`, a `group_by`/`agg` or an `over`. Where a count is
  compared with a group's rows and not the table's, the sentence says so.
- A line cites the issue whose title and body name the gap that it records,
  such as [#228](https://github.com/bj-data-eng/dageist/issues/228) for a null
  with an explicit dtype. Check each citation against that issue when the line
  is written and when it is reviewed.
- A reason can say that a count equals the number of rows by chance
  ([#232](https://github.com/bj-data-eng/dageist/issues/232)). Such a reason
  is true only where both Polars engines give the same answer. Where one
  Polars engine takes a cell and the other refuses it, the line of the cell
  cites [#430](https://github.com/bj-data-eng/dageist/issues/430). It also
  names the Polars engine. Before you file cells under a wide line, ask each
  Polars engine about each shape that the line would name.
- Write a reason that names a number of Polars threads only from five runs of
  the grid file. Four of them set `POLARS_MAX_THREADS` to 1, 2, 3 and 4. The
  fifth leaves the variable unset. `DAGEIST_GRID_THREADS` sets the threads that
  judge cells, not those of Polars. If no line of a change depends on the
  threads, its report says so.
- If a cell fails in one run and passes in another, report the cell by its
  name. Never run it again to make it pass. A cell that varies by chance gets
  a `Known` line marked `shared`. The reason of that line says what varies.
- Some checks occur only in a debug build of Polars, such as a `debug_assert!`
  or an overflow check. Push the `Known` line for such a check under
  `cfg!(debug_assertions)`. The line also says what a release build does
  there. Some outcomes occur only in a release build of Polars, such as a wrap
  where a debug build panics. Give such an outcome a line of its own under
  `cfg!(not(debug_assertions))`. This line says what a debug build does there,
  so that a run in the `measure` profile names every cell too.
- A panic in a new grid can already be a known Polars bug. Before you call it
  a new candidate, search the `Known` lines of the other grids. Also search
  [#292](https://github.com/bj-data-eng/dageist/issues/292), which has an index of
  the Polars bugs by test file, and `tmp/polars-issues/inbox/` of the main
  checkout, which holds the newest findings. Findings about Polars itself follow
  `dageist-polars`.

## Run And Read A Grid

- Run one grid command at a time on a machine. A grid command is one that runs
  the `grids` target, alone or with the other targets of the harness. All
  worktrees share [the lock for grid
  commands](references/grids.md#take-the-lock-for-a-grid-command). Builds and all
  other checks keep the parallelism that the repository guide gives.
- Every `Known` line names cells. A quick run reports no line with zero cells,
  so read the count that the tally prints for each line. Justify each line that
  has a count of zero. A `shared` line is not checked for staleness or for an
  axis that the grid lacks. Thus, mark a line `shared` only in two cases.
  Either another grid holds the same list, or a cell fails in some runs and
  passes in others.
- The tally prints the count of each line, not its cells. To list the cells of
  a line, remove it in a temporary run with `DAGEIST_GRID_ALL=1`. Its cells are
  then unnamed, and the run lists each of them. After the run, restore the
  line. Commit nothing from that run.
- Each run writes to its own `DAGEIST_GRID_TALLY_DIR` and log files. For
  example, use one folder for the failing run of the test-only commit and
  another for the run after the change. This is necessary because a run writes
  `<grid>.json` over any file of that name. The earlier tally is the "before"
  of the comparison.

## Campaigns

- Some cases are outside what a grid can hold (what the data decide on rows,
  refusals that Polars names in an order that varies, a cause in the harness).
  A fuzz limit is only for these cases. It always has a Polars control. A
  match of the refusal's words does not replace this control.
- A batch widens a campaign limit only for a disagreement that its own entries
  cause. The campaign generator (`allowed_fuzz/generate.rs`) learns each new
  parameter kind that the batch adds.
- A new entry changes what the fixed seed of `allowed_fuzz` draws. Thus, a run
  after the change can find a case that all earlier runs missed. If the
  generator then needs a fix, put it in a separate commit before the test-only
  one.
