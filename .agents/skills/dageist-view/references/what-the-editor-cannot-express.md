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
  the list of a word holds and how a value is drawn. `listedGroups` in
  [engineLists.ts](../../../../ui/packages/steps/src/engineLists.ts) makes a
  component that ignores the groups fail to compile.
- [parts.ts](../../../../ui/packages/steps/src/model/parts.ts): the table of the
  parts and of what a person can do to each, as
  [the next section](#the-table-of-parts) describes.
- [controls.ts](../../../../ui/packages/steps/src/model/controls.ts): the control
  of each parameter.
- [catalogue.ts](../../../../ui/packages/steps/src/model/catalogue.ts): the
  catalogue as the editor indexes it, with the parameters that the head of a step
  draws.
- [offers.ts](../../../../ui/packages/steps/src/model/offers.ts): the offers of a
  position, grouped for the lists, with the root functions and
  their order.
- [rootFunctions.ts](../../../../ui/packages/steps/src/model/rootFunctions.ts):
  the layout of a top-level function.
- [report.ts](../../../../ui/packages/steps/src/model/report.ts): a run's report,
  prepared for display beside the rows and at the end of a step.

## The Table Of Parts

`PARTS` in [parts.ts](../../../../ui/packages/steps/src/model/parts.ts) has a row
for each part that the editor draws, such as a method, an entry of pairs or a line
of a condition. A part has a form, a place or both. Its form gives the actions on
what it holds, such as choosing another thing. Its place gives the actions on the
part where it stands, such as moving it among others. TypeScript refuses a row that
leaves out one of these actions.

Each cell says one of these things of its action:

- The editor offers it, always or with the time that it does not.
- The editor offers it by other means than the list of the part's own word.
- The editor does not offer it yet, or offers it to a pointer alone, with the reason.
  `limits.ts` takes each such cell as a declared gap.
- There is nothing to offer, with the reason.

A component draws the words of a part that has side actions in a
[`PartUnit`](../../../../ui/packages/steps/src/PartUnit.tsx). It names the part and
gives the side actions, which are those that a list ends with. These facts do not
compile:

- A side action that the row of the named part does not offer.
- A side action that the row offers and the component leaves out.
- A part that says what a word holds, with no part that says where it stands.

A word can name several parts, such as a column that is the root of an expression
and a line of a condition. Its list ends with the actions of all of them. In the
package of the step editor, the linter lets only `PartUnit.tsx` import the design
package's `SyntaxUnit`.

[parts.test.ts](../../../../ui/packages/steps/src/model/parts.test.ts) holds a second
copy of the state of every cell, written from what a person finds in the editor. The
state of a cell therefore changes only together with that copy.

[shown.ts](../../../../ui/packages/steps/src/model/shown.ts) says which parts a document draws. It
follows the document as the components do, with the functions of the model that they call. The
gallery names the parts of each example with it, and
[gallery.test.ts](../../../../ui/packages/steps/src/model/gallery.test.ts) fails for a part that no
example draws. A component that draws a part in another place changes `shown.ts` too.

The table states some facts by hand. No compiler or test holds them to the
components:

- The cells of a part that is drawn in no `PartUnit`, such as the name of a named
  expression, but for those that the item on `choose` and `set` names.
- The cells for `fill` and `append`, which no component gives.
- Which part a component names for the words that it draws.
- The rows of a list for `choose`, `set` and `wrap`. A test compares `choose` and `set`
  with the groups that `words.ts` gives the word, where the row names one. It compares
  `wrap` with `extend`, whose list holds the functions.
- That an action that is offered only sometimes is ever given, and that a move has an
  index to go to.
- That an action is offered by the means that its cell names, such as the number that
  moves a step.
- The words of a cell, which say why or by what means.

To add an action to a part, change its cell, give the action in its component, change
the copy in `parts.test.ts` and remove its key from
[limits.test.ts](../../../../ui/packages/steps/src/model/limits.test.ts). For `choose`
or `set` on a part whose row names a word, also give that word the group in
`words.ts`. If other parts name the same word and lack the action, give the part a
word of its own first.

## The Four Tests

Four tests in `ui/packages/steps/src/model/` hold the editor to what the engine
and the host allow. The host writes their input as fixtures in
[ui/packages/host/fixtures/](../../../../ui/packages/host/fixtures/catalogue.json).

`FOUND_BY` in `limits.ts` says what finds each kind of gap: the grid, census or
corpus test, or the table of parts. Each of these three tests fails in two cases.
One case is a gap that it finds and the list lacks. The other is a gap that the
list holds and it no longer finds. The change that draws a part will therefore
remove its gap.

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
   `limits.ts` with its reason. The gap of an action is declared by its cell in
   `parts.ts`. Remove the gap that the change draws.
4. Write the reason without an issue number. A list shows the reason beside a
   disabled entry, and
   [limits.test.ts](../../../../ui/packages/steps/src/model/limits.test.ts) holds
   each reason to that form.
