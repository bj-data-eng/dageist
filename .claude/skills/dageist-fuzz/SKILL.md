---
name: dageist-fuzz
description: Build, run and judge the grids and campaigns that hold dageist's engine to Polars - axes, cells, the judge, Known lines, tallies and campaign limits - on the dageist-fuzz framework. Use for any grid or campaign work, and for every brief that writes or reviews one.
---

# Dageist Fuzz

The `dageist-fuzz` framework owns the generic mechanics of a grid: axes, cells,
judging on threads, `Known` lines and the tally. `dageist-polars-fuzz` builds
the grids and the campaign that hold the engine to Polars on it: the asker, the
judge, the world, the literals, the contexts and the axes from the catalogue.
`dageist-catalogue` says when a grid is the evidence for a change; this skill
says how a grid or a campaign is built, run and judged.

The procedures and commands are in this skill's references:

- [grids.md](references/grids.md): hold a rule to Polars with a grid, write a
  grid, and the sizes the harness asks.
- [campaigns.md](references/campaigns.md): the campaign target, its fixed
  seed, focused campaigns, kept cases and limits.
- [worker-parity.md](references/worker-parity.md): hold a grid to the real
  worker.
- [framework.md](references/framework.md): check the framework itself.

## Build A Grid

- Cross every class of the world, `List` and `Array` included. Where a rule
  treats classes of one dtype group differently, such as `Int8` and `Int64`, a
  quick run keeps one of each with `one_of_each` and the rule's own kind, and
  the thinning says so.
- A `List` or `Array` receiver takes the literals of its inner dtype's class
  (`literals::one_of(inner.class())`), because the framework gives no literal
  of a nested class.
- Cross a parameter that holds an expression in every form it can be given: a
  column, one value of a column, the first row of a column, a literal, a null
  with an explicit dtype and a literal without an explicit dtype. Cross the
  first row where a null row or a table with no rows changes what Polars says.
- Cross each Boolean parameter and each option of a call with every class the
  grid of the pairs crosses, unthinned by a quick run, because an option can
  change which dtypes a call takes. Where a grid crosses fewer, the axis names
  the leave-out, and the leave-out is true for every option.
- Where a rule reads the edges of a bound, a quick run keeps the value on each
  side of each edge, such as `0`, `-1` and `2^32`. A positional thin
  (`of_run(.., n)`) does not; group the values by what the rule reads, as
  `sign_and_dtype_of_integer` does.
- Where a grid holds a dtype in full, a quick run keeps one choice of each time
  unit, time zone and precision the walk claims, from the grid's own unthinned
  axis, since `World::columns_of_run` keeps one column for each dtype group. A
  grid that holds a time-zone claim crosses a time zone other than UTC.
- Every branch the code tells apart has a cell, the default arm included; a
  quick scale that thins an axis keeps one of each, shown by mutating each. A
  branch no cell or test can reach is removed, except an input check at a
  boundary that outside callers can reach.
- Give each axis only to the choices the other axes can take. A grid whose
  tally shows many cells set aside or unbuildable is split by what each choice
  applies to; a `Known` line does not hide such cells.
- Name a grid's leave-outs on its axes in the commit that first builds them.
  A leave-out the module doc lists is also a `.leave_out` on its axis, and an
  axis's doc says what it crosses and nothing it does not.
- A shared axis carries only leave-outs that are true for every grid that uses
  it; whoever changes a shared axis checks each of those grids.
- Where an axis built from the framework replaces a hand-made one and its
  cells no longer hold something the old ones did, the axis names that, with
  why no judged coverage is lost.
- A grid's name is unique: its tally is written as `<name>.json`, so a second
  grid of the same name overwrites the first.
- Some grids name entries in lists, such as the calls a `Known` line covers or
  the calls a grid writes. For a new entry, find the entries it is built like,
  search the grids for lists that name them, and add the new entry where the
  reason holds for it.

## Ask Polars

- A grid asks Polars only through `Question::judge` or `panics::watch`, so
  that a panic is a cell's outcome and a broken Polars stops the run.
- Where a panic or a refusal differs by Polars engine, the grid has an engine
  axis, asked with `Question::on`, and its `Known` lines name the engine. A
  grid of a step on a table asks each engine: `Question::on` for the step and
  `ask::collect_on` for the select after it.
- Where a parameter reads a value written alone differently from `pl.lit` of
  it, as `value` of `fill_null` and `subset` of `unique` do, the grid builds
  the bare form as Python does; a form the text form cannot write yet cites
  [#408](https://github.com/bj-data-eng/dageist/issues/408).
- The items of one select give different output names; otherwise Polars
  refuses the step for the repeated name alone and the cell shows nothing else.
- An entry whose argument sets the length of a column has its size read from
  the document, in the context it stands in, before Polars is asked, as
  `extension.rs` does for `extend_constant` and `sample.rs` for a sample with
  replacement. A case past the bound is held back: no plan, no schema and no
  rows. The guard gets tests for a size past the bound, a size at it and a size
  it cannot read. The rule for any probe is in `dageist-catalogue`.

## Hold Dtypes

- Every dtype the walk gives, and every dtype a later call meets, is compared
  with what Polars plans in grid cells (`Question::with_dtypes`, or a grid of
  the calls that follow the entry); value tests alone are not enough. Where
  Polars resolves the schema and then refuses or panics at execution, the
  dtypes are compared too (`Question::with_dtypes_beyond_the_rows`).
- Where the walk claims more than the class, the grid compares the full dtype,
  with its time unit, time zone, width and precision, with the one Polars
  resolves (`exact_root_dtype_difference`, `exact_method_dtype_difference`,
  `exact_end_dtype_difference` in `judge.rs`).
- A grid holds stored `List` and `Array` columns as well as lists and arrays
  built from expressions.
- Where the walk stops without an answer it records `not_known` words, and the
  question of a grid that can reach that step has `.cannot_tell(...)`, so that
  the cells the walk cannot tell are counted and named; mutating the stop away
  shows it. A cell where the walk cannot tell and Polars refuses is agreement
  and takes no `Known` line. Where Polars is meant to refuse it, the walk
  refuses it by a rule; until it does, the report names the gap for the issue
  that owns it.

## Known Lines And Reasons

- A `Known` line names its cells by the axes its reason speaks of: its pattern
  names the table, class and form the reason speaks of, and does not rely on
  Polars' behaviour to stay narrow. Words from `.saying` narrow a line by what
  was said and are never its only scope. A new method in a generic grid gets
  lines whose pattern names it.
- A pattern that matches two axes by `contains_one_of` also matches the
  reverse order and every pair of the same kind: scope it with `is`, `one_of`
  or `has_one_of`, or name every pair it matches.
- A reason says what each form in its cells is, what the walk does there, what
  Polars does there, and why they part. Check the walk's side against its
  source and Polars' side with a probe that builds the cell's own expression,
  with each literal as the document builds it. A reason carried over from
  another grid's line is checked again, and a line whose reason differs by
  value is split.
- A reason and a comment on an axis are checked against every cell of their
  own grid.
- A reason, a leave-out or a comment that says no grid crosses something, or
  that every row or choice holds something, is checked against every choice of
  every axis it speaks of, on its own grid and on any grid it names; one cell
  makes it false. Say what the axis holds or lacks.
- A reason or a comment names the condition it holds under, such as the
  engine, the context, the form of the literal or the data; says "such as"
  where its list is not complete; and states no count that another grid or
  round can move. Name in a comment only dtypes the axis holds, and count a
  grid's refused cells by cause from its tally before describing them.
- A sentence on what Polars takes or refuses names the context it holds in,
  such as a `select`, a `group_by`/`agg` or an `over`, and says so where a
  count is compared with a group's rows and not the table's.
- A line cites the issue whose title and body name the gap it holds, such as
  [#228](https://github.com/bj-data-eng/dageist/issues/228) for a null with an
  explicit dtype; each citation is checked against that issue when the line is
  written and when it is reviewed.
- A reason that says a count is the rows by chance
  ([#232](https://github.com/bj-data-eng/dageist/issues/232)) is true only
  where both Polars engines answer alike. A cell one engine takes and the
  other refuses cites [#430](https://github.com/bj-data-eng/dageist/issues/430)
  and names the engine. Before filing cells under a wide line, ask each engine
  for each shape the line would name.
- A reason that names a number of Polars threads is written only from runs of
  the grid file at `POLARS_MAX_THREADS` 1, 2, 3 and 4 and without the variable;
  `DAGEIST_GRID_THREADS` sets the threads that judge cells, not Polars'. Where
  no line of a change depends on the threads, its report says so.
- A cell that fails in one run and passes in another is reported by its name,
  never rerun to green. A cell that varies by chance gets a `Known` line marked
  `shared`, with a reason that says what varies.
- A `Known` line for a check only a debug build of Polars makes, such as a
  `debug_assert!` or an overflow check, is pushed under
  `cfg!(debug_assertions)`, and says what a release build does there. An
  outcome only a release build of Polars gives, as a wrap where a debug build
  panics, is a line of its own under `cfg!(not(debug_assertions))`, which says
  what a debug build does there, so that a run in the `measure` profile names
  every cell too.
- A panic met in a new grid may already be a known Polars bug: search the
  other grids' `Known` lines and the drafts in `tmp/polars-issues/` of the
  main checkout, which a worktree does not share, before calling it a new
  candidate. Findings about Polars itself follow `dageist-polars`.

## Run And Read A Grid

- Every `Known` line names cells. A quick run does not report a line that
  names none, so read the count the tally prints for each line and justify any
  line with none. Mark a line `shared` only where another grid holds the same
  list, or for a cell that fails only in some runs: a `shared` line is checked
  neither for staleness nor for an axis the grid lacks.
- The tally prints the count of each line, not its cells. To list a line's
  cells, take the line out in a throwaway run with `DAGEIST_GRID_ALL=1`, so
  that its cells are unnamed and every one is listed, then put it back and
  commit nothing from that run.
- Each run writes to its own `DAGEIST_GRID_TALLY_DIR` and its own log files,
  such as one folder for the failing run of the test-only commit and one for
  the final run: a run writes `<grid>.json` over any file of that name, and the
  earlier tally is the "before" of the comparison.

## Campaigns

- A fuzz limit is only for what a grid cannot hold (what the data decide on
  rows, refusals Polars names in no fixed order, a cause in the harness), and
  always has a Polars control, never a match of the refusal's words alone.
- A batch widens a campaign limit only for a disagreement its own entries
  cause. The campaign generator (`allowed_fuzz/generate.rs`) learns each new
  parameter kind the batch adds.
- A new entry changes what the fixed seed of `allowed_fuzz` draws, so the final
  run can find a case no earlier run did. A fix the generator then needs goes
  in its own commit before the test-only commit.
