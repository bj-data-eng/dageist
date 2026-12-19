---
name: dageist-catalogue
description: Change and verify what dageist's engine allows, refuses or reports - catalogue entries, rules, the walk, the grids and the tables - against Polars. Use for every such change, and for every brief that implements or reviews one, whatever the brief leaves out.
---

# Dageist Catalogue

The goal now is a complete catalogue. Grids run at quick scale so that each
catalogue batch lands, and edge cases wait for their own work. Verification
has no time limit: each check runs to its end. These hold for every change to
what the engine allows, refuses or reports, in every brief, whatever a brief
leaves out. The commands are in the repository guide's command inventory and
in [the how-to](../../../docs/how-to.md); this skill does not repeat them.

## Verify A Change

- **A grid judged by Polars is the evidence.** Every rule, and every context
  in which the walk judges a call, is held by a grid in
  [`crates/dageist-polars/fuzz/tests/grids/`](../../../crates/dageist-polars/fuzz/tests/grids/main.rs),
  asserted both ways. A grid is built only from the framework's axes: the
  catalogue's entries, parameters and calls, the classes and the table of
  the world, the literals at the edges of every class and the contexts,
  in `dageist-polars-fuzz`, on the mechanics of
  `dageist_fuzz::grid`. What a grid leaves out of an axis is named on the
  axis with why. Build or extend it before the fix: the grid's failing
  cells are the test-only commit, and the fix follows. A new entry has no
  failing cells to show, as no cell of it can be built before it exists: its
  grid is committed with it or before it, no failing run is claimed, the
  report says so, and mutants of the entry, its rules and its builder show
  that for each mutant a grid fails, or a test fails where no grid can see
  the difference. A change to an existing entry, rule or the
  harness in the same batch keeps the order. Every outcome other
  than agreement is a `Known` line with a true reason, scoped no wider than
  what it names. A change to a grid keeps or widens its coverage, shown by
  its tally before and after. How to write one is in
  [the how-to](../../../docs/how-to.md#hold-a-rule-to-polars-with-a-grid).
- **Grids run quick, never full.** Every run of the grids during a batch,
  between edits and at its end, is at `DAGEIST_GRID_SCALE=quick`, the grids
  that ask the rows of every cell included. A full run of every cell runs
  only when the user asks for one.
- **Fuzz campaigns run only when the user asks.** A disagreement a campaign
  finds becomes a grid axis or cell first, then a walk fix or a `Known`
  line. A fuzz limit is only for what a grid cannot hold (what the data
  decide on rows, refusals Polars names in no fixed order, a cause in the
  harness), and always has a Polars control, never a match of the
  refusal's words alone.
- **Edge cases wait.** A batch fixes what its own entries need. A
  disagreement beyond them gets a `Known` line that cites the issue
  tracking it, and the batch goes on; the fix is later work.
- **Run what the change touches.** Between edits, run the grid being
  extended and the focused tests of the code changed. After the last code
  change, run the checks of each changed package, the host, the view and
  the API once, with quick grids.
- **That one run is the evidence.** Whoever made the change runs the checks
  after the last change. The coordinator runs no check of its own and reruns
  none: a reviewer reads that run's logs, a gap or a failure in them is a
  finding, and whoever made the change fixes it and runs the checks again.
- **Reviews judge the grid.** A reviewer reads whether the grid's axes cover
  the rule and whether each `Known` line and limit is true and narrow, and
  probes Polars where in doubt. A small fix after an accepted review gets a
  review of that fix alone.
- **The engine stays strict where Polars skips a part.** A refusal of a part
  Polars does not evaluate is stricter by design, not a gap to close;
  [the explanation](../../../docs/explanation.md#what-the-tables-are-checked-against)
  gives the rule. Where Polars panics in some contexts on a form it is meant to
  refuse, the walk may require the safe form everywhere, such as a literal
  with an explicit dtype, so that the walk need not follow the form to each
  context and call that reads it, and a grid names it with a `Known` line.
- **The walk models what Polars is meant to accept, not its bugs.** An
  expression Polars is meant to accept is allowed, even where it panics
  whatever its values: the worker reports "Polars panicked", the step is
  avoided, and the grid
  names the cells with a `Known` line as a Polars bug candidate. An
  expression Polars is meant to refuse but panics on instead, such as a
  string given as an offset, is refused by a rule. Polars' documentation and
  typing, the same expression in another context or engine, and upstream's
  answer show what it is meant to accept. A value that makes an otherwise
  valid expression fail, such as a date out of the range of `Date`, is not
  refused.

## Review A Batch

- A review of a batch, first or focused, has several reviewers read the range
  in parallel, each through one lens: rules true to Python Polars, grid
  coverage both ways, `Known` lines true and narrow, builder value tests, and
  docs, generated artifacts and commit hygiene. One verifier per lens tries to
  refute that lens's findings against the source and Polars, with one verdict
  per finding. A heavier review, such as three refuters for each finding, runs
  only when the user asks for it.
- Reviewers read the code and run bounded Python probes. At most one agent
  builds the branch for them.
- A brief, an issue text or a pull request text is checked once before it is
  sent or posted, and a second time only if the first check found a false
  claim about Polars.
- Blocking findings and cheap advisories are fixed on the branch. Other
  advisories go to their tracking issue without a fix round.
- One agent implements a batch: its entries share files, and the machine does
  not hold parallel builds of Polars.

## Probe Polars Within A Bound

Polars builds a range, a repeat, a padding, a linear space and any column that a count or a length decides at once, and
refuses no size first. A probe that asks for a range of `Datetime` values by an interval that is too fine, or for a padding to a
length that is too long, can fill the memory of the machine it runs on. So before a probe, a grid or a test asks Polars of
such a call, in Python or through the engine:

1. Compute how many values, characters or fields the call makes, from the arguments, with no call to Polars: a
   range from its bounds and its step, a repeat or a padding from its count or its length, over the rows or the groups
   that evaluate it.
2. Ask only where that is under about a million values. A cell that makes more is judged from its count, and says so: in a
   grid it is a cell that is not asked, with a `Known` line that gives the reason.
3. Never run a batch of probes in parallel unless each of them is bounded this way.

A timeout is no substitute: memory fills before it ends the probe.

## Offer What Polars Offers

- Build and offer only an operation's current forms. A deprecated form is
  [omitted](../../../docs/how-to.md#omit-a-deprecated-form) once the form that
  replaces it covers every use and is catalogued; a bug that needs a
  deprecated form is first tried in the current form.
- A method is not held back because a promise it makes about the data can be
  false, as `set_sorted`'s can. Grid cells whose outcome then depends on the
  rows are `Known` lines decided by the data.
- Progress is the falling count of `NotYetCatalogued` items in
  [`left_out.rs`](../../../crates/dageist-catalog/src/left_out.rs); a batch
  report gives it before and after.

## What Review Rounds Have Found

- A `Known` line's reason, and a comment on an axis, is checked against every
  cell of its own grid, with each literal as the document builds it. A
  reason carried over from another grid's line is checked again. Its pattern
  names the table, class and form the reason speaks of, and does not rely on
  Polars' behaviour to stay narrow.
- Every branch the code tells apart has a cell, the default arm included; a
  quick scale that thins an axis keeps one of each, shown by mutating each.
- A new entry reaches every grid that iterates the catalogue, so the final
  run covers the whole `grids` and `tables` targets and the host, never a
  filter of them.
- A check that fails once and passes on a rerun is a finding, not a pass.
- New walk state reaches calls the batch does not name. The first brief
  lists every reader of it, each with a grid axis.
- A claim about one of Polars' engines names it, the in-memory engine or the
  streaming engine. The streaming engine runs a lazy frame by default. Every
  grid of a step on a table has an engine axis.
- A panic met in a new grid may already be a known Polars bug: search the
  other grids' `Known` lines and the drafts in `tmp/polars-issues/` of the
  main checkout, which a worktree does not share, before calling it a new
  candidate. Findings about Polars itself follow
  `dageist-polars`.
- When `main` moves and its lock names crates the offline cache lacks, the
  work stops and the user is asked before anything is fetched.
