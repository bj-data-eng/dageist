# Hold A Rule To Polars With A Grid

A random campaign draws a literal from a few values and a call from many, so it does not reach every
combination a rule is about: the edges of a dtype, a value written as a literal of another dtype than its own, every
call a key may hold. A grid crosses them all at once and has Polars judge every cell, so a gap is one named
cell and not one review round later. The
[explanation](../../../../docs/explanation.md#grids-settle-what-a-campaign-does-not-reach) says what the grids hold.

A grid is built from two layers. The framework's mechanics are `dageist_fuzz::grid`, in
[`crates/dageist-fuzz/src/grid/`](../../../../crates/dageist-fuzz/src/grid/mod.rs): axes of labelled choices, the
product of them, the threads that judge every cell, the `Known` lines and the tally. The engine's half is the
package `dageist-polars-fuzz`, in [`crates/dageist-polars/fuzz/`](../../../../crates/dageist-polars/fuzz/src/lib.rs):
the judge of a cell (`judge`), the one table every grid runs on (`world`), the literals at the edges of every
class (`literals`), every context (`contexts`), and the axes the catalogue and the tables
give (`axes`). The grids are in `crates/dageist-polars/fuzz/tests/grids/`. A run of a change is at quick scale;
a run that judges every cell of every grid runs only when the user asks for one:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids literal::
```

Five grids of the literals, whose tests are named `at_the_rows`, ask the rows of every cell, where the other
grids ask the schema and the rows only where the walk refuses. They run with the rest; to run them alone:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids \
  literal::at_the_rows -- --nocapture --test-threads 1
```

A run can be smaller where a full one is not needed. `DAGEIST_GRID_SCALE=quick` keeps of each thinned axis the
choices its rule keeps, one value in several of each kind, one dtype of each kind of class, each temporal class
its own, one call of each family and behaviour the tables measure, and the tally says how each axis was thinned.
`DAGEIST_GRID_SAMPLE=<cells>` judges about that many cells of each grid, spread over every axis, and says how
long the whole grid would take on the same threads. Sampled and thinned runs still check for differences no line
names and for lines specific to the grid that name axes it lacks. Full runs also check for stale lines and too
few judged cells.

To project every grid on a build:

```sh
DAGEIST_GRID_SAMPLE=20000 cargo test --offline --locked -p dageist-polars-fuzz --test grids \
  -- --include-ignored --nocapture --test-threads 1
```

`DAGEIST_GRID_THREADS` sets how many threads judge the cells (the cores the host has, up to 8),
`DAGEIST_GRID_DEADLINE_SECS` how long a cell may take before the run ends naming it (60), and
`DAGEIST_GRID_ALL=1` names every cell of a failure and not the first 80. With `--nocapture` each grid prints
its tally: the cells of each kind, what decided them, how many cells a second it was judged at, what each
axis leaves out and why, how a quick run thinned it, how long the run took or a sample projects, and how
many cells each line names.
`DAGEIST_GRID_TALLY_DIR` writes the same as `<grid>.json` in that folder, which is how a change shows that a
grid keeps or widens its coverage: run the grid before and after, and compare the two files.

A run can also have the real worker judge the cells a second time, with `DAGEIST_GRID_WORKER`: see
[how to hold a grid to the real worker](worker-parity.md). Every grid reports on its
`second judge` line how many cells the worker judged, or that worker parity was skipped.

## Write a grid

A new grid lists no method, parameter, class, table or literal by hand. Some existing grids still do, such as
the entry ids in `group_keys.rs` (`CUM_SUM_CALLS`), `named_and_indexed.rs`, `group.rs` and `kernels.rs`
(`ROLLING_BY`), and the classes in `horizontal.rs` and `gathering.rs` (`OF_EACH_DTYPE`). Each axis comes from the
framework, and what an axis leaves out it names, with why:

| What varies | Where it comes from |
| --- | --- |
| The column a step runs on | `World::get().classes(name)` (one column of each class) or `columns(name)` (with the dtypes no class stands for); a cell's table is `World::of(&[labels])` |
| A literal | `literals::every_value()` (or `edge_integers`, `edge_floats`, `edge_strings`) and `literals::dtype_words()`; `literals::one_of(class)` and `null_of(class)` for one of a class |
| A method, a parameter, a call | `axes::entries`, `expression_parameters`, `literal_parameters` (by role), `aggregates`, `not_aggregating`, `calls_that_do` (by what the tables say a call does), `calls_on`; `axes::call_of`, `filler` and `method_given` build them |
| The context of an expression | `contexts::contexts(name)` or `step_contexts(name)`, and `contexts::at(context, expression, table)` |
| The options of a call | `axes::settings(entry, column)` |
| The order of two operands | `axes::orders(name)` |

1. Write a struct that derives `Default`, the point: what each axis sets.
2. Make a `Grid::new(name)` and add each axis with `.axis(choices, set)`. Narrow an axis with
   `keep_unless`, which names each choice it drops with the reason, never by building a shorter list. A
   form the catalogue holds no axis of, such as how a numeric literal stands in a condition or a struct, is a named
   case: a `Choices::of` of its own labelled shapes, each with what makes it a shape and not a call.
3. Keep every choice: a full run keeps every cell of the grid it replaces, or more, and a grid that grows
   takes longer to run, which is what its coverage costs. Say how a quick run thins a large axis with
   `thin(Scale::of_run(), every)` or `one_of_each(Scale::of_run(), rule, kind)`, or the run-scale axes
   `literals::values_of_run`, `literals::dtype_words_of_run`, `World::columns_of_run` and
   `axes::calls_of_run`, and for an axis of a grid's own `literals::of_run`, `literals::words_of_run`,
   `literals::sign_and_dtype_of_integer` and `Column::dtype_group`, so that a quick run still meets every kind of choice.
4. Judge every cell with `grid.judge(|point| question.judge(build(point)))`, where `build` returns the
   `Case` of the point or the words of why it cannot be built. The `Question` says which refusals answer
   it; ask `Depth::Execution` where the outcome depends on the rows (a strict cast of a value, a length, a
   panic). A cell the walk refuses by a rule, which names no stage, or by what the tables recorded on
   rows is asked the rows before it is called a disagreement; one the walk says Polars refuses at the
   plan is held to the plan, so a plan that allows it is a disagreement. `Question::with_dtypes`
   also holds the class the walk gives at each location of a step both allow to Polars' dtype there, and
   `Question::cannot_tell` says which words of what the walk cannot tell answer the question.
   `Question::holding_none`, with `with_names` and `cannot_tell`, holds an item the walk gives no expression
   to what Polars plans for it: where Polars plans no column for it and no other name of the step differs
   the cell agrees, and where it plans one the cell is one the walk cannot tell, or one whose names differ.
5. Give `assert_agree` the cells that are known to differ, each as a `Known` line with the pattern of its
   axes (`is`, `starts`, `one_of`, `contains_one_of`, `has_one_of`), the words of what was said
   (`saying` or `saying_one_of`) and a reason written for a reader: the walk refuses only, Polars refuses
   only, the catalogue refuses only, the dtype differs, and every unbuildable cell and every cell set
   aside. A line that several grids hold is `shared`. A line that names no cell fails as stale, and a line
   that names an axis the grid does not have fails too, except a `shared` line, which neither check reads. A disagreement is fixed, with a failing grid test
   committed first, or listed with its reason and filed.

A cell that Polars panics on is no crash of the run: a panic is Polars' answer, the outcome `Polars panicked`, which a
line names with its reason. A cell asked in process that does not end names itself and ends the run, since a thread
cannot be stopped, so ask a cell that may hang in a child process, below, or build it as unbuildable with the reason
`Polars never ends` and list it.

The tally of a grid says how its cells are asked where that is not the run itself: its `asked` line, and `asked` in its
JSON, from `Grid::asked`. A grid whose cells are asked in a child is built from its cells (`Cells::grid`), and one whose
whole run is in a process of its own, with no panic hook for the cells Polars panics on, as the grids built beside
`in_fresh_process` are, is built by `grid_in_a_process_of_its_own`. A test fails a file of the grids that does either and
builds the framework's grid itself, except the time zone grids, which run in a process of their own for the environment
of the zone policy and not for a cell.

A cell that ends the process it is asked in, as a segmentation fault does, which no `catch_unwind` reaches,
is asked in a child process, never in the test's own. The module `child` of the grids starts the test
program again to serve the cells of one grid over its standard input and output: the grid gives the child
a cell by an id it can build the cell from, with a test that serves its cells, and the child asks the engine
and then Polars and answers with the cell's sorted verdict. Where the child ends, the cell is sorted as the
end of the process the engine was asked in or, where the engine had answered, of the process Polars was
asked in, the outcome `the child was ended by a signal`, and the next cell is asked in a child started again.
Every wait has a deadline: a cell is given the framework's own, `DAGEIST_GRID_DEADLINE_SECS`, less ten seconds, so
that a child that does not answer is ended and read by the harness and not by the framework ending the process,
and a child that closed its output is waited for ten seconds and ended. A child that does not answer in time is
ended, started again for the next cell, and its cell is the outcome `Polars did not answer`, "Polars did not
answer in N seconds", which a `Known` line may name; the run goes on. Only a child ended by Polars, which the
last sentence of this paragraph describes, and a missed deadline are taken as what became of a cell: a child
that exits, cannot be started or cannot be asked is a failure of the harness, and its cell is unbuildable, which no `Known` line names. The grids `group_window` (the window in the aggregates,
and the window in the condition of `having`) and `window_keys` are asked so, and `group_window` also holds a
control that asks Polars alone in a child of the cells that bound what ends it, and asserts that Polars does not
end where the groups do not outnumber the rows; where they do, Polars reads out of its memory and may end, refuse or
give the groups, in one profile or another, so that the control holds only that the engine refuses the cell and the
grid names the cells where Polars gives the groups with a `shared` line. Where the keys of a group by are held to what Polars gives of the same keys made a column, a cell has
a `reference`: the select that makes the keys a column, and a group by whose keys are not those values is
`Wrong`, the values Polars never wrote. The harness assumes that the test program can start itself again by
its own path, and that a child's standard output carries the lines the protocol marks with `@@` among the test
harness's own. A child that Polars ends is ended by a signal on Unix, which `ExitStatusExt::signal` reads, and on
Windows by an access violation (`0xC0000005`) or a fail-fast exception (`0xC0000409`), which its exit code
holds; any other exit status is a failure of the harness.

When a campaign finds a case that disagrees, reduce it as [the campaigns reference](campaigns.md) describes and then add it to a grid. The
value of its literal is a choice on the axis of the values; a call, a class or a context the grid does not
cross widens the axis that names it, which comes from the framework, so the grid holds the finding and every
neighbour of it, and the campaign need not find the next one.

## Ask Polars Only A Size You Have Counted

What a probe, a grid or a test may ask Polars of a call that a count or a length sizes is in the repository's
[catalogue skill](../../dageist-catalogue/SKILL.md#probe-polars-within-a-bound). This section holds the
harness's own bounds.

A sample with replacement draws all its values at once, from the count it is given, and refuses no size first: `n` is cast
to a 32-bit count, so billions of values, and a `fraction` makes the length times the fraction. Without replacement Polars
refuses a size past what it follows before it makes anything, so only a sample with replacement is held back, and no cell
without replacement is left out for its size. A sample with replacement draws at most as many values as its size times
what it is called on, for each column, group, window or list it samples, and none from an empty one, so the samples of a
document draw at most the product of their sizes times the values they follow, whatever else the document does. The guard in
`crates/dageist-polars/fuzz/src/sample.rs` holds that product to 16, a fraction to 3 and a document to two such samples,
and reads a size only where it cannot be wrong: a literal of at most 16, a Boolean and a null counting as 1, with no method
after it and a dtype that holds its value, and, in a document of one step, the length of the table, or a column alone or
with `first`, `last`, `min` or `max`. A cast, a string, arithmetic and any other size are unread, and so is a size that is
not a literal in a document of several steps, and the guard holds the case where it cannot read one. The guard is read from
the document with no Polars but the reading of the connected tables of a step, before the case is built, planned or run,
and a grid's axis leaves out each cell that it holds by name and asks the same sizes without replacement. The adapter's
builders hold a coarser bound where they are built for tests, a thousand values, a fraction of 3 and no cast in a size, as a
last backstop that no run is meant to reach; the guard holds everything it holds. The worker-parity run asks the real worker,
which is built without the feature, so there the guard stands and the builders' check does not.

`str.zfill` panics on the padding, the width less the characters of the string, being past 65,535, and not on the width: `'a'`
padded to 65,536 is written, with 65,536 characters, while `''` padded to 65,536 and `'a'` padded to 65,537 panic. A width
past 65,535 over strings long enough still makes rows times width characters, so count what a cell makes before asking: ask
Polars of it only where the rows times the wider of the width and the strings are under about a million characters, as the
grid's strings of 5,000 characters are, and judge a cell of more from its count. Over no rows nothing is made, and any width
is safe to ask. The grids of
[what Polars panics on](../../../../docs/explanation.md#what-polars-panics-on-of-a-size-or-a-count) ask Polars of a plan they write by
hand with no check in it, in `crates/dageist-polars/fuzz/tests/grids/panic_support.rs`, because the plan the engine builds
holds the checks and the harness's own asker builds through the same functions. They run like any grid:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids zfill_width
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids repeat_count
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids group_keys
```

How much memory a query may take, and how many threads it may use, are not decided here: they are settings the engine's
worker is started with (issue #343), and Polars bounds its own memory by them.
