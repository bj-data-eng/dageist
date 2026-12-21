# What The Editor Cannot Express

The step editor draws what the engine allows. It declares each part that it cannot
draw as a gap, with the reason, in
[limits.ts](../../../../ui/packages/steps/src/model/limits.ts). This reference
maps where the editor decides and how four tests hold it to the engine and the
host. It also tells what to do when a test fails.

## Where The Editor Decides

The decisions about a part of an expression are pure functions in
[`ui/packages/steps/src/model/`](../../../../ui/packages/steps/src/model/words.ts).
The components in `ui/packages/steps/src/` call these functions. They draw the
result. The arrangement stays with them: the placement, the folding to the room
on a line and the look of a word. Each file of the folder starts with a comment
that says what it decides:

- [words.ts](../../../../ui/packages/steps/src/model/words.ts): the groups that
  the list of a word holds, the actions of a part and how a value is drawn.
  `listedGroups` in
  [engineLists.ts](../../../../ui/packages/steps/src/engineLists.ts), `actionsOf`
  and `noAddition` make a component that ignores the model fail to compile.
- [controls.ts](../../../../ui/packages/steps/src/model/controls.ts): the control
  of each parameter.
- [catalogue.ts](../../../../ui/packages/steps/src/model/catalogue.ts): the
  catalogue as the editor indexes it, with the parameters that the head of a step
  draws.
- [offers.ts](../../../../ui/packages/steps/src/model/offers.ts): the offers of a
  position, grouped for the lists, with the functions that an expression begins
  with and their order.
- [rootFunctions.ts](../../../../ui/packages/steps/src/model/rootFunctions.ts):
  the layout of a top-level function.
- [report.ts](../../../../ui/packages/steps/src/model/report.ts): a run's report,
  prepared for display beside the rows and at the end of a step.

## The Four Tests

Four tests in `ui/packages/steps/src/model/` hold the editor to what the engine
and the host allow. The host writes their input as fixtures in
[ui/packages/host/fixtures/](../../../../ui/packages/host/fixtures/catalogue.json).

`FOUND_BY` in `limits.ts` says which of the grid, census and corpus tests finds
each kind of gap. Each of these three fails in two cases. One case is a gap that
it finds and the list lacks. The other is a gap that the list holds and it no
longer finds. The change that draws a part will therefore remove its gap.

- [grid.test.ts](../../../../ui/packages/steps/src/model/grid.test.ts) reads
  `offers-grid.json`, the grid of every call that the engine allows at every
  context after everything that can come before it. It runs the model's
  functions over every cell and checks three facts:
  - Each root that leads to the cell can have a method added after it.
  - Each entry that the engine allows there can be picked or made, and has a row
    in the list.
  - Each parameter and option of the entry gets a control.

  The test also asks of each position of a context whether some word draws it. A
  root that cannot have a method added is one gap, however many entries the
  engine allows after it.
- [states.test.ts](../../../../ui/packages/steps/src/model/states.test.ts)
  takes each outcome of a step, each cause of a refusal and each state of its
  rows that the host can report. It asks whether the editor says something for
  each of them. It compares nothing with the declared gaps, because no state of a
  report is a gap. A step after one that failed on the rows is one such state.
  The host reports such a step as not reached and names the step that failed. The
  editor says beside its row which step failed.
- [census.test.ts](../../../../ui/packages/steps/src/model/census.test.ts) reads
  `census.json`, which holds the variants that the grid does not list. The host
  writes it from its Rust types, so each new variant of a type reaches it
  automatically.
  [census.rs](../../../../crates/dageist-tauri/src/report/census.rs) explains how.
  The test decodes the census with the host package's decoders. It asks the
  model's functions whether the editor has a plan for each variant. A variant
  with no plan will fail the test, with its words, until the editor draws it or
  `limits.ts` declares it with its reason.
- [corpus.test.ts](../../../../ui/packages/steps/src/model/corpus.test.ts) rebuilds
  whole documents from the five `corpus-*.json` fixtures, which the grid and the
  census cannot do. The
  [corpus module](../../../../crates/dageist-tauri/src/corpus/mod.rs) explains how
  the documents are made and what keeps them complete.

A change to the engine or the host that adds a variant therefore changes a
fixture. The tests will tell what is left to draw. After such a change, refresh
the fixtures as
[the page of host snapshots](../../../../docs/reference/host-snapshots.md)
says.

## How The Corpus Test Rebuilds A Document

[corpus.test.ts](../../../../ui/packages/steps/src/model/corpus.test.ts) and
[corpus-gaps.ts](../../../../ui/packages/steps/test-support/corpus-gaps.ts)
decode each document and its report and prepare the report with `prepareRun`. The
`@file` comment of `corpus-gaps.ts` lists the action that each kind of part needs.
These facts are not in that comment:

- A step is one of the steps that the list adds. Its `sayingOf` gives rows or a
  problem.
- A root is picked from the list at the location that the walk reports for the
  expression.
- The row of the list for a method is stopped by the engine where the walk
  refused the method. The row is open where the walk allowed the method.
- Each expression inside an argument is rebuilt in the context that the walk
  reports for it.

A part that the editor cannot build is a declared gap, or the test fails. The
failure names the document, the step, the way down to the part and the problem.
The test names in `corpus.test.ts` show what else the test can fail on. One
example is a corpus that lacks the documents of a function.

## How The Three Tests Fit

The grid test covers locations. It runs every entry at every context and every
kind of what comes before it, with every root that leads there. It holds no
document.

The census covers kinds. It lists every variant of a type that the host or the
engine has, with the words that show it.

The corpus covers depth. It holds the parts together, in documents that the
engine made and reported. It shows parts that the grid and the census miss. Two
examples are a parameter of a step that the editor does not offer and an
expression that the walk gives no context.

## What The Grid Test States By Hand

Some of what the grid test asks is a statement that no component calls. The
statements are in
[insertionPoints.ts](../../../../ui/packages/steps/test-support/insertionPoints.ts),
which builds them from the functions above. Each statement limits what the test
proves:

- The components compose their words by their structure. The test states which
  words stand at a location, so a component that moves a word is not caught.
- The test states which group of a list an entry is picked from. The constants
  that the reading of a document uses name the column, the literal, `then` and
  `otherwise`. The test does not check that `col` is picked as a column and `lit`
  as a literal.
- The parameters that the editor sets for `col`, `lit` and `when` are in
  `SET_BY_THE_ENTRY` of `controls.ts`. The test does not check the drawings of
  these three entries against it.

## Change The Declared Gaps

1. Run `npm --prefix ui run test` after a change to the engine, the catalogue or
   a fixture.
2. Read the failure. It names the variant, the part or the gap that the editor
   lacks or no longer lacks.
3. Draw the part in the model and the components, or declare the gap in
   `limits.ts` with its reason. Remove the gap that the change draws.
4. Write the reason without an issue number. A list shows the reason beside a
   disabled entry, and
   [limits.test.ts](../../../../ui/packages/steps/src/model/limits.test.ts) holds
   each reason to that form.
