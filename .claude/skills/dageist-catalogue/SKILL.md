---
name: dageist-catalogue
description: Change and verify what dageist's engine allows, refuses or reports - catalogue entries, rules, the walk, the grids and the tables - against Polars. Use for every such change, and for every brief that implements or reviews one, whatever the brief leaves out.
---

# Dageist Catalogue

The goal now is a complete catalogue. Grids run at quick scale so that each
catalogue batch lands, and edge cases wait for their own work. Verification
has no time limit: each check runs to its end. These hold for every change to
what the engine allows, refuses or reports, in every brief, whatever a brief
leaves out. The commands are in the repository guide's command inventory and in
this skill's references; this skill's rules do not repeat them. How a
grid or a campaign is built, run and judged is in `dageist-fuzz`.

The procedures for the catalogue are in this skill's references:

- [add-entries.md](references/add-entries.md): add entries to the catalogue.
- [omit-a-deprecated-form.md](references/omit-a-deprecated-form.md): omit a
  deprecated form.
- [refresh-the-tables.md](references/refresh-the-tables.md): refresh the tables
  of allowed combinations.

A batch is a group of Polars operations catalogued together under one issue
and landed as one pull request.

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
  its tally before and after. How to write one is in `dageist-fuzz`.
- **Grids run quick, never full.** Every run of the grids during a batch,
  between edits and at its end, is at `DAGEIST_GRID_SCALE=quick`, the grids
  that ask the rows of every cell included. A full run of every cell runs
  only when the user asks for one.
- **Fuzz campaigns run only when the user asks.** A disagreement a campaign
  finds becomes a grid axis or cell first, then a walk fix or a `Known`
  line. What a fuzz limit may hold is in `dageist-fuzz`.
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
- **A change of text alone keeps the run.** A fix round that changes only
  text (the reason of a `Known` line or of a leave-out, a comment or a
  document) and no pattern, `.saying` word, kind or other code keeps the
  previous final run as the evidence for cells and outcomes, because a line
  names its cells by its kind, pattern and `.saying` words and never by its
  reason (`Known::names` in `crates/dageist-fuzz/src/grid/known.rs`). For such
  a round, in place of the run above and its tally counts, the final run is
  Clippy of each changed package, `cargo fmt --all -- --check`, and the
  round's diff, which shows that it changes nothing else; its report names the
  earlier run it keeps and, beside each changed reason, the log line that
  counts its cells. A test that reads a changed text runs, so search the tests
  for each changed text first: `samples.rs` finds a line by the end of its
  reason, `(#461)`. A message the engine says, a rule's statement and a string
  a test compares are not such text. A changed reason is still checked
  against the cells the kept run names, as `dageist-fuzz` says.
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
  answer show what it is meant to accept, and so do neighbouring methods
  that take the same argument. A value that makes an otherwise valid
  expression fail, such as a date out of the range of `Date`, is not refused.
- **A value that is wrong whatever the rows is refused.** An expression whose
  value is wrong whatever the rows, such as a silent wrap in a release build,
  is refused by a rule, like one Polars panics on. A cell that panics in a
  debug build is probed in the release wheel too, and a difference only the
  debug build makes is named so in its `Known` line.

## Write A Rule

- A rule's statement names what it refuses and one reason that is true in
  both Polars engines, on a table with rows and on one with none. A clause
  that holds for some cases, or for one engine, goes in a `Known` line scoped
  to those cells; the rest of a message follows `TERMINOLOGY.md`.
- Where a rule judges several parts of one call, it follows the order in
  which Polars checks them: read that order in the native code in
  `vendor/polars`, probe each branch, and give the first check that answers,
  such as a null list answering with nulls, before the later ones.
- A rule judges only what the document writes, such as a list literal. What
  depends on the value of an expression is left to Polars, with a `Known` line
  where Polars refuses.
- A rule that reads a time unit, a time zone or a precision reads it inside
  `List` and `Array` at every depth.
- The walk claims a dtype in full only where it knows its time unit, time
  zone, precision and scale, width and fields, and otherwise claims the class
  alone.

## Test A Change

- For each new or changed entry, rule or builder, apply two mutations in
  place, such as a wrong result dtype in one builder and one new rule turned
  off. Run the grids at quick scale on each, keep each diff beside its log
  with the number of failing cells and tests, and revert it with `git
  checkout` of the files it changed before the final run. A mutation is never
  committed.
- Grids compare what is allowed, refused and planned, not values, so each new
  builder has a value test in `crates/dageist-polars/src/catalog/tests/`. Its
  expected values are derived independently, by hand or from the Python
  Polars release, with the derivation in the test's comment, and mutating the
  builder makes it fail.
- Build each entry as Python Polars builds it: read Python's wrapper of the
  method in `vendor/polars/py-polars` (`api/polars/python.txt` shows which
  methods are built in Python) and give the builder the same behavior, what
  the wrapper changes included, such as one row for a table of no column. A
  value test covers each case the wrapper changes.
- A value test of a parameter with options uses inputs on which each option
  gives a different result, and mutating each option makes it fail.
- A new engine question and each new branch of the editor get an
  editor-level test of every arm, an engine failure (`QueryError::Engine`)
  included. A new question is also added to the contract's wire tests in
  `crates/dageist-engine-contract/tests/`.

## Commit And Report

- The test-only commit holds the grids and no `Known` line that excuses a
  failing cell. The commit that adds an entry or a fix carries the `Known`
  lines its cells need, and generated files go in the commit of their source.
- A commit's `Refs:` lines name the issue it serves and each issue its own
  added lines cite, and no other.
- Every check of the final run exits 0 in that run; a check rerun alone after
  a fix does not replace it. The report lists each command of that run with
  its exit code and log path, and quotes tally counts from its log
  (`-- --nocapture` for the `grids` target).
- After the last refresh, recount every number in `docs/` that the change
  moves (entries, rules, contexts, classes, the corpus's documents and its
  size, grids) from the refreshed fixtures, and give the command in the
  report.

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
  [omitted](references/omit-a-deprecated-form.md) once the form that
  replaces it covers every use and is catalogued; a bug that needs a
  deprecated form is first tried in the current form.
- A method is not held back because a promise it makes about the data can be
  false, as `set_sorted`'s can. Grid cells whose outcome then depends on the
  rows are `Known` lines decided by the data.
- A note in `left_out.rs` that keeps an item out is checked, before it is
  written or kept, against the walk (does a mechanism already do what it says
  is missing?) and against Polars (does the panic or refusal it names still
  happen in the pinned release?).
- Progress is the falling count of `NotYetCatalogued` items in
  [`left_out.rs`](../../../crates/dageist-catalog/src/left_out.rs); a batch
  report gives it before and after.

## What Review Rounds Have Found

- A new entry reaches every grid that iterates the catalogue, so the final
  run covers the whole `grids` and `tables` targets and the host, never a
  filter of them.
- A check that fails once and passes on a rerun is a finding, not a pass.
- New walk state reaches calls the batch does not name. The first brief
  lists every reader of it, including each expression walked twice (a join's
  `on`) and each named before it is walked (a condition), each with a grid
  axis or a test.
- A claim about one of Polars' engines names it, the in-memory engine or the
  streaming engine. The streaming engine runs a lazy frame by default.
- When `main` moves and its lock names crates the offline cache lacks, the
  work stops and the user is asked before anything is fetched.
