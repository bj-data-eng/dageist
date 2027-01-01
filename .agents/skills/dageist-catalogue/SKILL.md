---
name: dageist-catalogue
description: Change what the dageist engine allows, refuses or reports. Verify each change against Polars. The work includes catalogue entries, rules, the walk, the grids and the tables. Use for each such change, and for each brief that implements or reviews one, whatever the brief leaves out.
---

# Dageist Catalogue

The current goal is a complete catalogue. Grids run at quick scale so that each
batch lands. Edge cases wait for their own work. Verification has no time limit.
Each check runs to its end.

The sentences above apply to each change to what the engine allows, refuses or
reports. They apply in every brief, whatever the brief leaves out. The commands
are in the command inventory of the repository guide and in the references of
this skill. The instructions below do not repeat them. `dageist-fuzz` tells how
to build, run and judge a grid or a campaign.

The references of this skill hold these procedures and facts:

- [add-entries.md](references/add-entries.md): add entries to the catalogue.
- [omit-a-deprecated-form.md](references/omit-a-deprecated-form.md): omit a
  deprecated form.
- [refresh-the-tables.md](references/refresh-the-tables.md): refresh the tables
  of allowed combinations.
- [the-tables.md](references/the-tables.md): the four tables of allowed
  combinations, and where each fact about them lives.
- [the-catalogue.md](references/the-catalogue.md): the owners of each fact
  about the catalogue and the checks that hold it to Polars.
- [counts-of-values.md](references/counts-of-values.md): find the owner of each
  fact about counts of values, and the checks that a change to a count needs.
- [functions-of-several-expressions.md](references/functions-of-several-expressions.md):
  the rules, source files and grids of list literals, business-day calls and
  the functions that read several expressions.
- [frame-steps.md](references/frame-steps.md): the facts of the frame steps
  that keep, number, fill, shift, clear, reshape or reduce the rows of a table.
- [the-step-that-groups.md](references/the-step-that-groups.md): the calls of a
  step that groups, and the aggregation context.
- [lists-arrays-and-structs.md](references/lists-arrays-and-structs.md): how
  the tables read lists, arrays and structs.
- [omitted-forms.md](references/omitted-forms.md): the left-out items, the
  omitted forms, the rules that refuse a panic and the panics that no rule
  refuses.
- [patterns.md](references/patterns.md): the pattern kind, how Polars decides
  that a pattern is valid, and the methods that take or match patterns.
- [ranges-and-repeats.md](references/ranges-and-repeats.md): how the engine
  counts ranges and repeats, and which ranges it refuses.
- [polars-panics.md](references/polars-panics.md): the calls on which Polars
  panics of a size or a count, and the checks that refuse them.
- [temporal-kinds.md](references/temporal-kinds.md): the time zone kind, the
  duration string, the parts of a temporal value and the functions that make
  one.

A batch is a group of Polars operations that are catalogued together under one
issue and that land as one pull request.

## Run Only The Focused Grids

This rule is temporary. It applies to each change until the catalogue is
complete. [#689](https://github.com/bj-data-eng/dageist/issues/689) holds the
run of all grids on the complete catalogue, the correction of its mismatches
and the removal of this rule.

- **The focused grids of a change** are the new and the changed grids, and the
  grids of the rules and the entries that it changes. A change of shared code,
  such as an axis, a class or `known.rs`, adds only the grids that show its
  effect. Run them at quick scale.
- **All other grids wait for #689.** Until then, they are not affected checks of
  a change. They are not on the list of long checks, and the condition to land
  does not include them. Their `Known` lines wait too. Their absence is no
  finding of a review. The report says in one sentence that they wait.
- **The filter of a grid command** is the module or the test, such as `ewm::`,
  and not the name of the grid. Give several filters after `--`. Make sure that
  each filter ran a test.
- **Each other affected target** of `dageist-polars-fuzz` runs with no filter.
  Give `--lib` or `--test` for each one, because a command with no target option
  also runs all grids.

All other checks, the mutations and the reviews stay as this skill gives them.

## Review Before The Long Checks

This order applies to each change that gets a review, a batch or a single fix.
The short checks are those of step 2. Each other check that the change affects
is a long check, and so is each mutation. A long check runs one time, after a
review accepts the change.

1. **Implement.** Run a grid or a test when the code, a `Known` line or an
   expected value needs its result. Limit the run to that grid or test. Before
   you change an existing grid, run it to get its earlier tally. The failing
   grid of a test-only commit also runs in this step.
2. **Run the short checks.** These are:
   - Clippy of each changed package and `cargo fmt --all -- --check`
   - the commands that write the generated files again. The test runs that follow
     them in a refresh procedure are long checks, except those that an item below
     names.
   - the tests of `dageist-catalog`, `dageist-editor` and `dageist-text`, if the
     change affects them. These packages build without Polars.
   - the scripts `check` and `test` of the view, if the change adds an entry or a
     rule. For such a change, also run the host's tests of the corpus and the
     census (`cargo test --offline --locked -p dageist-tauri -- corpus:: census::`).
     These checks find a handwritten list that lacks the new entry or rule. Run
     all of them after the refresh of the snapshots.
   - the targets `document`, `framework`, `tables` and `allowed_fuzz` of the
     harness (`dageist-polars-fuzz`) in a debug build, and Clippy of
     `dageist-engine-client`, if the change adds a class, adds or widens a rule,
     or changes the harness. The grids of such a change already build Polars, so
     these runs are short. They find a test helper, a count or the size of a type
     that the change makes wrong, and a step of `framework` that a rule refuses.
     Apart from the refresh of the tables, the runs of these targets in the
     `measure` profile stay long checks.
3. **List the long checks.** Put them in the report, under "Checks after the
   review". Name each mutation with the grid or the test that must fail on it.
   The list includes the checks of each package that depends on a changed one,
   such as the core, the engine client, the host with the real worker and the
   worker dispatch.
4. **Review and correct.** A fresh reviewer reads the change and each round of
   corrections, until a review accepts the change. A long check that is missing
   from the list is a finding. At this point, the missing log of a long check is
   no finding.
5. **Run the list.** First, rebase the branch onto `origin/main`. Run again each
   short check that the corrections or the rebase affect. If the rebase has a
   conflict, reviewers read its resolution until a review accepts it. Then run
   each check of the list. A mutation passes when the grid or the test named for
   it fails. A changed grid passes when its tally also shows no loss of coverage.
6. **Land or correct.** If each check passes, land the change. If a check fails,
   correct the fault. Reviewers read that correction only, until a review accepts
   it. Then run each check that the correction affects again. The other results
   stay the evidence.

## Verify A Change

- **A grid that Polars judges is the evidence.** Each rule has a grid in
  [`crates/dageist-polars/fuzz/tests/grids/`](../../../crates/dageist-polars/fuzz/tests/grids/main.rs)
  that holds it. Each context in which the walk judges a call also has one. Each
  grid asserts its rule or context both ways.

  Build a grid only from the axes of the framework, in `dageist-polars-fuzz`,
  on the mechanics of `dageist_fuzz::grid`. These axes are the entries,
  parameters and calls of the catalogue, and the classes and the table of the
  world. They also include the literals at the edges of every class, and the
  contexts. On each axis, name what the grid leaves out of it, with the reason.

  Before the fix, build or extend the grid. Its failing cells are the test-only
  commit, and the fix follows. In the same batch, a change to an existing entry
  or rule, or to the harness, keeps this order. A cell of a new entry needs the
  entry to exist first. For this reason, the entry has no failing cells to show.

  Commit the grid of a new entry with the entry or before it. Do not claim a
  failing run for the entry. State this in the report. Mutants of the entry,
  its rules and its builder show that each one makes a grid fail. Where no grid
  can see the difference, they show that a test fails instead.

  Each outcome other than agreement is a `Known` line with a true reason. Its
  scope is no wider than what it names. A change to a grid keeps or widens its
  coverage. The tally of the grid, before and after, shows this.
  `dageist-fuzz` tells how to write a grid.
- **Grids run at quick scale.** During a batch, every run of the grids is at
  `DAGEIST_GRID_SCALE=quick`. This includes the grids that ask the rows of
  every cell. A full run of every cell occurs only when the user asks for one.
- **Fuzz campaigns run only when the user asks.** A disagreement that a
  campaign finds becomes a grid axis or cell first. Then it becomes a walk fix
  or a `Known` line. `dageist-fuzz` tells what a fuzz limit may hold.
- **Edge cases wait.** A batch fixes what its own entries need. A disagreement
  beyond these entries gets a `Known` line that cites the issue that tracks it.
  The batch continues. The fix is later work.
- **Run what the change touches.** The long checks hold the affected grids, at
  quick scale, and each affected test that is no short check. A grid file
  affects one grid. Shared code, for example an axis or `known.rs`, affects all
  of them. Of the affected grids, only the
  [focused grids](#run-only-the-focused-grids) run. If a change affects the host, the
  view, the API or their generated files, the list holds the checks of each.
  Leave out each check that the change does not affect.
- **The last run of each affected check is the evidence.** The author runs the
  checks. The coordinator runs no checks. This includes a repeat of a run.

  Before the long checks, a reviewer reads the source, the list of these checks
  and the logs that exist. A failure in a log that the change does not intend is
  a finding. The author fixes each finding.
- **A change of text alone keeps the earlier runs.** These instructions apply to
  a fix round that changes text: the reason of a `Known` line or of a
  leave-out, a comment or a document. The round keeps each pattern, `.saying`
  word, kind and other code unchanged. It keeps the earlier runs of the
  affected checks as the evidence for cells and outcomes. This is because a
  `Known` line names its cells by its kind, pattern and `.saying` words, never
  by its reason (`Known::names` in `crates/dageist-fuzz/src/grid/known.rs`).

  Such a round needs Clippy of each changed package,
  `cargo fmt --all -- --check` and its diff. The diff shows that the round
  changes nothing else. The report of the round names the earlier runs that it
  keeps. Beside each changed reason, it also names the log line that counts its
  cells.

  First, search the tests for each changed text. Run each test that reads one
  of these texts. For example, `samples.rs` finds a line by the end of its
  reason, `(#461)`. A message that the engine says, the statement of a rule and
  a string that a test compares are not such text. Also check each changed
  reason against the cells that the kept runs name, as `dageist-fuzz` says.
- **Reviews judge the grid.** A reviewer reads whether the axes of the grid
  cover the rule, and whether each `Known` line and limit is true and narrow. If
  a point is in doubt, the reviewer probes Polars. If a small fix comes after an
  accepted review, reviewers read only that fix.
- **The engine stays strict where Polars skips a part.** A refusal of a part
  that Polars skips is stricter by design. It is not a gap to close.
  [How A Case Is Judged](../dageist-fuzz/references/how-a-case-is-judged.md#a-subexpression-that-polars-does-not-evaluate)
  states this principle.

  Where Polars panics in some contexts on a form that it is meant to refuse,
  the walk may require the safe form everywhere. A literal with an explicit
  dtype is an example of a safe form. With the safe form everywhere, the walk
  does not have to follow the form to each context and call that reads it. A
  grid names this requirement with a `Known` line.
- **The walk models what Polars is meant to accept, not its bugs.** The walk
  allows an expression that Polars is meant to accept. This applies even where
  Polars panics on the expression whatever its values. Then the worker reports
  "Polars panicked". The step is avoided. The grid names the cells with a
  `Known` line as a Polars bug candidate.

  A rule refuses an expression that Polars is meant to refuse but panics on
  instead, such as a string given as an offset. Several sources show what
  Polars is meant to accept. They are its documentation and typing, and the
  answer of upstream. The same expression shows it too, in another context or
  in another of Polars' engines. Neighbouring methods that take the same
  argument also show it.

  A value that makes an otherwise valid expression fail is not refused. An
  example is a date out of the range of `Date`.
- **A value that is wrong whatever the rows is refused.** A rule refuses an
  expression whose value is wrong whatever the rows. A silent wrap in a
  release build is an example. The treatment is the same as for an expression
  that Polars panics on. If a cell panics in a debug build, probe it in the
  release wheel too. If the debug build alone makes a difference, the `Known`
  line of the cell says so.

## Write A Rule

- The statement of a rule names what it refuses. It also gives one reason that
  is true in Polars' in-memory and streaming engines, on a table with rows and
  on an empty one. A clause that is true for some cases, or for one of Polars'
  engines, goes in a `Known` line. Scope that line to the cells where the clause
  is true. The rest of a message follows `TERMINOLOGY.md`.
- Where a rule judges several parts of one call, it follows the order in which
  Polars checks these parts. Read that order in the native code in
  `vendor/polars`. Probe each branch. Give the first check that answers before
  the later ones. An example of such a check is a null list that answers with
  nulls.
- A rule judges only what the document writes, such as a list literal. It leaves
  to Polars what depends on the value of an expression. Where Polars refuses, a
  `Known` line records this.
- A rule that reads a time unit, a time zone or a precision does so inside
  `List` and `Array` at every depth.
- Where the walk knows the time unit, time zone, precision and scale, width and
  fields of a dtype, it claims that dtype in full. Otherwise, it claims the
  class alone.

## Test A Change

- For each new or changed entry, rule or builder, apply two mutations in
  place. Examples are a wrong result dtype in one builder and one new rule
  that you disable. The mutations are long checks. Run the grids at quick scale
  on each one. Keep its diff beside its log, with the number of failing cells
  and tests. Before the next run, revert it with `git checkout` of the files
  that it changed. Never commit a mutation.
- Grids compare what is allowed, refused and planned, but not values. For this
  reason, give each new builder a value test in
  `crates/dageist-polars/src/catalog/tests/`. Derive the expected values
  independently, by hand or from the Python Polars release. Put the derivation
  in a comment of the test. A mutation of the builder makes this test fail.
- Build each entry as Python Polars builds it. Read the wrapper of the method
  in `vendor/polars/py-polars`. `api/polars/python.txt` shows which methods are
  built in Python. Give the builder the same behavior, including each change
  that the wrapper makes. An example is one row for a table with no columns. A
  value test covers each of these changes.
- For a parameter with options, the value test uses inputs on which each
  option gives a different result. A mutation of each option makes the test
  fail.
- Give each new engine question and each new branch of the editor an
  editor-level test of every arm. These arms include an engine failure
  (`QueryError::Engine`). Also add each new question to the wire tests of the
  contract in `crates/dageist-engine-contract/tests/`.

## Commit And Report

- The test-only commit holds the grids, but no `Known` line that excuses a
  failing cell. The commit that adds an entry or a fix carries the `Known`
  lines that its cells need. Put each generated file in the commit of its
  source.
- The `Refs:` lines of a commit name only the issue that it serves and each
  one that its own added lines cite.
- When a change lands, the last run of each affected check exits 0, and no
  later change affects it. A mutation run exits with a failure. In the report,
  list each command with its exit code, its log path and the commit that it ran
  on. Quote the tally counts from these logs (`-- --nocapture` for the `grids`
  target).
- After the last refresh, use the refreshed fixtures to recount every number
  in `docs/` that the change moves (entries, rules, contexts, classes, the
  corpus's documents and its size, grids). In the report, give the command of
  this recount.

## Probe Polars Within A Bound

Polars builds a range, a repeat, a padding, a linear space and any column that
a count or a length decides, at once. It refuses no size first.

A probe can ask for a range of `Datetime` values by an interval that is too
fine. It can also ask for a padding to a length that is too long. Each of these
probes can fill the memory of the machine that it runs on. So, before a probe, a
grid or a test asks Polars of such a call, do these steps. They apply in Python
and through the engine:

1. From the arguments, compute how many values, characters or fields the call
   makes. Do not call Polars for this computation. For a range, use its bounds
   and its step. For a repeat or a padding, use its count or its length. The
   number is the total over the rows or the groups that evaluate the call.
2. Ask Polars only where that number is under about a million values. A cell
   that makes more is judged from its count, and it says so. In a grid, it is
   not asked, and a `Known` line gives the reason.
3. Run a batch of probes in parallel only when each of them has this bound.

A timeout does not replace this bound. The probe fills the memory before the
timeout ends it.

## Offer What Polars Offers

- Make sure that each form you build or offer is a current form of the
  operation. When the replacement of a deprecated form covers every use and is
  catalogued, [omit](references/omit-a-deprecated-form.md) that form. For a bug
  that needs a deprecated form, try the current form first.
- Do not exclude a method because a promise that it makes about the data can
  be false. `set_sorted` makes such a promise. A grid cell whose outcome then
  depends on the rows gets a `Known` line decided by the data.
- Some notes in `left_out.rs` exclude an item. Before you write or keep such
  a note, check it against the walk (does a mechanism already do what it says
  is missing?). Also check the note against Polars (does the panic or refusal
  that it names still happen in the pinned release?).
- Progress is the falling count of `NotYetCatalogued` items in
  [`left_out.rs`](../../../crates/dageist-catalog/src/left_out.rs). A batch
  report gives it before and after.

## What Review Rounds Have Found

- A new entry reaches every grid that iterates the catalogue, so it affects the
  whole `grids` and `tables` targets and the host. The checks of the change run
  `tables` and the host with no filter, and the
  [focused grids](#run-only-the-focused-grids) of `grids`.
- A check that fails once and passes on a rerun is a finding, not a pass.
- New walk state reaches calls that the batch does not name. The first brief
  lists every reader of this state, each with a grid axis or a test. The
  readers include each expression walked twice (a join's `on`) and each one
  named before it is walked (a condition).
- Where a rule keeps a crash or a wrong value out, find its class in the source before the first
  review: tests that ask samples of a class miss a form in each round. Write the condition of
  Polars that decides the path in the module doc or the comment of the rule. Hold the class by a
  test that asks each catalogued call as a part, over each option, and fails for an entry or an
  option that no form asks and that no recorded reason leaves out. Prefer a rule that names what is
  known to be safe.
- A claim about one of Polars' engines names it: the in-memory engine or the
  streaming engine. The streaming engine runs a lazy frame by default.
- When `main` moves and its lock names crates that are not in the offline cache,
  stop the work. Before you fetch anything, ask the user.
