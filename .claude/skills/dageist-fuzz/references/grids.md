# Hold A Rule To Polars With A Grid

A random campaign draws each literal from a small set of values and each call
from a large set. Thus it does not reach every combination that a rule is
about. These combinations include the edges of a dtype. They also include a
value written as a literal of a dtype other than its own, and every call that a
key can hold.

A grid crosses all of these combinations together, and Polars judges every
cell. Thus each gap shows as one named cell, instead of one review round later.
[The explanation](../../../../docs/explanation.md#grids-settle-what-a-campaign-does-not-reach)
says what the grids hold.

A grid has two layers. The first layer is the mechanics of the framework,
`dageist_fuzz::grid`, in
[`crates/dageist-fuzz/src/grid/`](../../../../crates/dageist-fuzz/src/grid/mod.rs).
These mechanics are the axes of labelled choices, their product, the threads
that judge every cell, the `Known` lines and the tally.

The second layer is the part of the engine, the package
`dageist-polars-fuzz`, in
[`crates/dageist-polars/fuzz/`](../../../../crates/dageist-polars/fuzz/src/lib.rs).
This package holds the judge of a cell (`judge`) and the one table that every
grid runs on (`world`). It also holds the literals at the edges of each class
(`literals`) and every context (`contexts`). Last, it holds the axes that the
catalogue and the tables give (`axes`).

The grids are in `crates/dageist-polars/fuzz/tests/grids/`. A full run judges
every cell of every grid. Start one only when the user asks for it. For a
change, use quick scale:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids literal::
```

Five grids of the literals ask the rows of every cell. Their tests have the
name `at_the_rows`, and they run with the rest. The other grids ask the schema,
and they ask the rows only where the walk refuses. To run the `at_the_rows`
tests alone, use this command:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids \
  literal::at_the_rows -- --nocapture --test-threads 1
```

Where a full run is not necessary, a smaller one is possible. On each thinned
axis, `DAGEIST_GRID_SCALE=quick` keeps the choices that the rule of that axis
keeps. These choices are one value in several of each kind and one dtype of each
kind of class. Each temporal class is a kind of its own. The choices also
include one call of each family and behaviour that the tables measure. The tally
says how the run thinned each axis.

`DAGEIST_GRID_SAMPLE=<cells>` judges about that many cells of each grid, spread
over every axis. It also says how long a full run of the grid takes on the same
threads. Sampled and thinned runs still check for each difference that no line
names. They also check for each line specific to one grid that names an axis
its grid lacks. Full runs also check for stale lines and for too few judged
cells.

To project the time of every grid on a build, use this command:

```sh
DAGEIST_GRID_SAMPLE=20000 cargo test --offline --locked -p dageist-polars-fuzz --test grids \
  -- --include-ignored --nocapture --test-threads 1
```

`DAGEIST_GRID_THREADS` sets how many threads judge the cells (the cores of the
machine, up to 8). `DAGEIST_GRID_DEADLINE_SECS` sets how long a cell can take
before the run ends and names it (60). `DAGEIST_GRID_ALL=1` names every cell of
a failure, instead of the first 80.

With `--nocapture`, each grid prints its tally. The tally shows the cells of
each kind, what decided them and the number of cells judged each second. It
also shows what each axis leaves out and why, and how a quick run thinned that
axis. Then it shows how long the run took or a sample projects, and how many
cells each line names.

`DAGEIST_GRID_TALLY_DIR` writes the same tally to `<grid>.json` in the folder
that it names. To show that a change keeps or widens the coverage of a grid,
use this variable. Run that grid before and after. Then compare the two files.

With `DAGEIST_GRID_WORKER`, a run can also have the real worker judge the cells
a second time. For the procedure, see
[how to hold a grid to the real worker](worker-parity.md). On its
`second judge` line, every grid reports how many cells the worker judged, or
that the run skipped worker parity.

## Write a grid

A new grid lists no method, parameter, class, table or literal by hand. Some
existing grids still do this. For example, `group_keys.rs` (`CUM_SUM_CALLS`),
`named_and_indexed.rs`, `group.rs` and `kernels.rs` (`ROLLING_BY`) list entry
ids, and `horizontal.rs` and `gathering.rs` (`OF_EACH_DTYPE`) list classes. Each
axis comes from the framework and names what it leaves out, with the reason. The
table gives the source of each axis:

| What varies | Where it comes from |
| --- | --- |
| The column a step runs on | `World::get().classes(name)` (one column of each class) or `columns(name)` (with the dtypes that no class stands for). `World::of(&[labels])` gives the table of a cell. |
| A literal | `literals::every_value()` (or `edge_integers`, `edge_floats`, `edge_strings`) and `literals::dtype_words()`. `literals::one_of(class)` and `null_of(class)` give one literal of a class. |
| A method, a parameter, a call | `axes::entries`, `expression_parameters`, `literal_parameters` (by role), `aggregates`, `not_aggregating`, `calls_that_do` (by what the tables say a call does), `calls_on`. `axes::call_of`, `filler` and `method_given` build them. |
| The context of an expression | `contexts::contexts(name)` or `step_contexts(name)`, and `contexts::at(context, expression, table)` |
| The options of a call | `axes::settings(entry, column)` |
| The order of two operands | `axes::orders(name)` |

1. Write a struct that derives `Default`. This struct is the point: it holds
   what each axis sets.
2. Make a `Grid::new(name)`. Add each axis with `.axis(choices, set)`. Narrow an
   axis with `keep_unless`, never with a shorter list. `keep_unless` names each
   choice that it drops, with the reason.

   The catalogue holds no axis for some forms, such as how a numeric literal
   stands in a condition or a struct. Such a form is a named case: a
   `Choices::of` of its own labelled shapes. Each shape holds what makes it a
   shape and not a call.
3. Keep every choice. A full run keeps every cell of the replaced grid, or more
   cells. A grid that grows takes longer to run. That time is the cost of its
   coverage.

   Say how a quick run thins a large axis, so that the run still meets every
   kind of choice. Use `thin(Scale::of_run(), every)` or
   `one_of_each(Scale::of_run(), rule, kind)`, or the run-scale axes
   `literals::values_of_run`, `literals::dtype_words_of_run`,
   `World::columns_of_run` and `axes::calls_of_run`. For an axis of the grid's
   own, use `literals::of_run`, `literals::words_of_run`,
   `literals::sign_and_dtype_of_integer` and `Column::dtype_group`.
4. Judge every cell with `grid.judge(|point| question.judge(build(point)))`.
   Here, `build` returns the `Case` of the point, or the words that say why the
   case cannot be built. The `Question` says which refusals answer it. Where the
   outcome depends on the rows (a strict cast of a value, a length, a panic),
   ask `Depth::Execution`.

   The walk can refuse a cell by a rule, which names no stage. It can also
   refuse a cell by what the tables recorded on rows. In both cases, the cell is
   asked the rows before it is called a disagreement. Where the walk says that
   Polars refuses a cell at the plan, the cell is held to that stage. A plan
   that allows such a cell is a disagreement.

   For a step that the walk and Polars both allow, `Question::with_dtypes` also
   holds the walk's class at each location to Polars' dtype there.
   `Question::cannot_tell` says which words, in what the walk cannot tell,
   answer the question.

   The walk gives some items no expression. `Question::holding_none`, with
   `with_names` and `cannot_tell`, holds such an item to what Polars plans for
   it. Where Polars plans no column for the item, and every other name of the
   step is the same, the cell agrees. Where Polars plans a column for the item,
   the cell is one that the walk cannot tell, or one whose names differ.
5. Give `assert_agree` the cells that are known to differ, each as a `Known`
   line. Each line holds the pattern of its axes (`is`, `starts`, `one_of`,
   `contains_one_of`, `has_one_of`), the words of what was said (`saying` or
   `saying_one_of`) and a reason written for a reader. The cells that differ are
   of these kinds: the walk alone refuses, Polars alone refuses, the catalogue
   alone refuses, or the dtype differs. Every unbuildable cell and every cell
   set aside also gets a line.

   A line that several grids hold is `shared`. If a line names no cell, it fails
   as stale. If a line names an axis that the grid lacks, it also fails. Both
   checks skip a `shared` line.

   Fix each disagreement, or list it with its reason. File each one that you
   list. Before the fix, commit a failing grid test.

If Polars panics on a cell, the run does not crash. The panic is the answer of
Polars, the outcome `Polars panicked`. A line names this outcome with its
reason.

A thread cannot be stopped. Thus, if a cell asked in process does not finish, it
names itself and stops the run. If a cell can hang, ask it in a child process,
as described below. As an alternative, build it as unbuildable with the reason
`Polars never ends`. Then list the cell.

Where the cells of a grid are not asked in the run itself, the tally says how
they are asked. The tally gives this on its `asked` line and as `asked` in its
JSON. Both come from `Grid::asked`. A grid whose cells are asked in a child is
built from its cells (`Cells::grid`).

A grid can instead run in full in a process of its own, with no panic hook for
the cells that Polars panics on. The grids built beside `in_fresh_process` run
in this way. `grid_in_a_process_of_its_own` builds such a grid.

A test fails each file of the grids that does either of these two things and
also builds the framework's grid itself. The time zone grids are the exception.
They run in a process of their own for the environment of the zone policy, not
for a cell.

Some cells end the process in which they are asked, as a segmentation fault
does. No `catch_unwind` reaches this end. The grids ask each such cell in a
child process.

The module `child` of the grids starts the test program again. This child
serves the cells of one grid over its standard input and output. The grid gives
it each cell as an id. In a test of the grid that serves its cells, the child
builds each one from the id. It asks the engine first and Polars next. Then it
answers with the sorted verdict of the cell.

If the child ends before the engine answers, the cell is sorted as the end of
the process that the engine was asked in. If the engine had answered, the cell
is sorted as the end of the process that Polars was asked in. In both cases,
the outcome is `the child was ended by a signal`. The next cell is then asked
in a child that is started again.

Every wait has a deadline. A cell gets the deadline of the framework,
`DAGEIST_GRID_DEADLINE_SECS`, less ten seconds. With this deadline, the harness
ends and reads a child that does not answer. Thus the framework does not end
the process. The harness waits ten seconds for a child that closed its output,
and then ends it.

If a child does not answer in time, the harness ends it and starts it again for
the next cell. The cell of that child gets the outcome `Polars did not answer`,
with the words "Polars did not answer in N seconds". A `Known` line can name
this outcome. The run continues.

Only two events count as the result of the cell of a child: an end by Polars
and a missed deadline. The paragraph below on Unix and Windows describes this
end. A child that exits, or that cannot be started or asked, is a failure of the
harness. The cell of such a child is unbuildable, and no `Known` line names it.

The grids `group_window` and `window_keys` ask their cells in a child.
`group_window` covers the window in the aggregates and the window in the
condition of `having`. It also holds a control.

The control asks Polars alone, in a child, of the cells that bound what ends it.
Where the groups are at most as many as the rows, it asserts that Polars does
not end. Where the groups outnumber the rows, Polars reads outside its memory.
Then it can end, refuse or give the groups, in one profile or another. Thus the
control holds only that the engine refuses such a cell. A `shared` line of the
grid names the cells where Polars gives the groups.

If a grid holds the keys of a group by to what Polars gives when it makes them
a column, a cell has a `reference`. The `reference` is the select that makes the
keys a column. A group by whose keys differ from this column is `Wrong`: it
gives values that Polars never wrote.

The harness assumes two things. First, the test program can start itself again
by its own path. Second, the standard output of a child carries the lines that
the protocol marks with `@@`, among those of the test harness.

On Unix, a child that Polars ends is ended by a signal, which
`ExitStatusExt::signal` reads. On Windows, such a child is ended by an access
violation (`0xC0000005`) or a fail-fast exception (`0xC0000409`). Its exit code
holds either value. Any other exit status is a failure of the harness.

When a campaign finds a case that disagrees, reduce the case as
[the campaigns reference](campaigns.md) describes. Then add it to a grid.

The value of the literal of the case is a choice on the axis of the values. A
call, a class or a context that the grid does not cross widens the axis that
names it. This axis comes from the framework. Thus the grid holds the finding
and each neighbour of it. The campaign then does not have to find the next one.

## Ask Polars Only A Size You Have Counted

Some calls take their size from a count or a length. The repository's
[catalogue skill](../../dageist-catalogue/SKILL.md#probe-polars-within-a-bound)
says what a probe, a grid or a test can ask Polars of such a call. This section
gives the harness's own bounds.

A sample with replacement draws all its values at once, from the count that it
gets. It refuses no size before it draws. Polars casts `n` to a 32-bit count,
so the size can be billions of values. With a `fraction`, the sample draws the
length times the fraction.

Without replacement, a sample refuses a size past the values of its receiver,
before it draws. Thus the harness holds back a sample with replacement only.
Its check of sizes passes every cell without replacement.

A sample with replacement draws at most its size times the values of its
receiver. This bound applies to each column, group, window or list that it
samples. The sample draws no value from an empty one. Thus, whatever else a
document does, its samples draw at most the product of their sizes times the
values of their receivers.

The guard in `crates/dageist-polars/fuzz/src/sample.rs` bounds that product to
16, a fraction to 3 and a document to two such samples. It reads a size only
where the reading is always correct. One such size is a literal of at most 16,
with no method after it and a dtype that can contain its value. In such a
literal, a Boolean and a null count as 1. In a document of one step, the guard
also reads the length of the table. There, it reads a column too, alone or
followed by `first`, `last`, `min` or `max`.

The guard does not read a cast, a string, arithmetic or any other size. In a
document of several steps, it reads a literal only. Where it cannot read a
size, it holds back the case. The guard reads the document before the harness
builds the case, resolves its schema or executes it. It uses Polars only to
read the connected tables of a step. The axis of a grid leaves out by name each
cell that the guard holds back, and asks the same sizes without replacement.

In a build for tests, the builders of the adapter apply a coarser bound. It
allows at most a thousand values and a fraction of 3. It also refuses a cast in
a size. It is a last backstop, which no run is meant to reach. The guard holds
back every case that this bound refuses.

The worker-parity run asks the real worker, which is built without the feature
for tests. Thus, in that run, the guard applies, but the check of the builders
does not.

`str.zfill` panics when its padding is more than 65,535. The padding is the
width less the characters of the string. The panic does not depend on the width
itself. For example, Polars writes `'a'` padded to 65,536, with 65,536
characters. But `''` padded to 65,536 and `'a'` padded to 65,537 panic.

Over strings that are long enough, a width of more than 65,535 still makes rows
times width characters. Thus, count what a cell makes before you ask Polars of
it. This count is the rows times the wider of the width and the strings. Ask
Polars of the cell only below about a million characters, as for the grid's
strings of 5,000 characters. If a cell makes more, judge it from its count. Over
zero rows, `str.zfill` makes no characters, and any width is safe to ask.

The grids of
[what Polars panics on](../../../../docs/explanation.md#what-polars-panics-on-of-a-size-or-a-count)
ask Polars of a plan without checks, which they write by hand in
`crates/dageist-polars/fuzz/tests/grids/panic_support.rs`. The reason is that
the plan of the engine contains the checks, and the harness's own asker builds
through the same functions. These grids run like the others:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids zfill_width
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids repeat_count
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids group_keys
```

The memory that a query can take, and the threads that it can use, are not
decided here. They are settings that the worker of the engine starts with
(issue #343). Polars bounds its own memory by them.
