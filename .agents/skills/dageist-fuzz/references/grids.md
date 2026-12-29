# Hold A Rule To Polars With A Grid

A random campaign draws each literal from a few values and each call from many. Thus it does not
reach every combination that a rule is about. Three examples are the edges of a dtype, a value
written as a literal of another dtype, and every call that a key can hold.

A grid crosses all of these combinations together, and Polars judges every cell. Thus each gap
shows as one named cell.

A grid is cheap to run, so it is a gate of the engine's tests. A campaign explores how calls
compose. The campaigns are ignored tests that run on request. A finding of a campaign becomes a new
choice or a new axis of a grid.

## Where The Grids Are

A grid has two layers. The first layer is the mechanics of the framework, `dageist_fuzz::grid`. The
[module doc](../../../../crates/dageist-fuzz/src/grid/mod.rs) names them: the axes of labelled
choices, their product, the threads that judge every cell, the `Known` lines and the tally.

The second layer is the package `dageist-polars-fuzz`. Its [front
door](../../../../crates/dageist-polars/fuzz/src/lib.rs) names these parts: the judge of a cell, the
world table, the literals, the contexts and the axes. The world table is the one table that every
grid runs on. The section "Write A Grid" says which function gives each axis.

The grids are in `crates/dageist-polars/fuzz/tests/grids/`, one file for each family of calls. The
module doc of each file says what its grids cross and what their axes leave out. The generated page
[grids](../../../../docs/reference/grids.md) lists each file and each grid.

Tests in the `framework` target hold the axes to the catalogue and the tables. Each class, each
context and each parameter that a rule reads by its role is on its axis or is left out by name. The
same holds for each dtype that has no class. Examples are
`every_class_and_every_dtype_without_one_has_a_column_or_is_named_as_left_out` and
`every_context_the_tables_measure_is_on_the_axis_or_named_as_left_out`. Thus each class or entry
that the catalogue gains is in every grid that crosses its kind.

## Run A Grid

Run each grid command of this page with [the lock](#take-the-lock-for-a-grid-command). A full run
judges every cell of every grid. Start one only when the user asks for it. For a change, use quick
scale. Until the catalogue is complete, a change runs only its
[focused grids](../../dageist-catalogue/SKILL.md#run-only-the-focused-grids), with a filter as in the
second command:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids literal::
```

Five grids of the literals ask the rows of every cell. Their tests have the name `at_the_rows`, and
they run with the rest. The other grids ask the schema. They ask the rows where the walk refuses a
cell. To run the `at_the_rows` tests, use this command:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids \
  literal::at_the_rows -- --nocapture --test-threads 1
```

Where a full run is not necessary, a smaller one is possible. On each thinned axis,
`DAGEIST_GRID_SCALE=quick` keeps the choices that the rule of that axis keeps. These choices are one
value in several of each kind and one dtype of each kind of class. Each temporal class is a kind of
its own. The choices also include one call of each family and behaviour that the tables measure. The
tally says how the run thinned each axis.

`DAGEIST_GRID_SAMPLE=<cells>` judges about that many cells of each grid, spread over every axis. It
also says how long a full run of the grid takes on the same threads. A sampled run and a thinned run
check each difference that no line names. They also check each line that is specific to one grid and
names an axis that the grid lacks. Full runs also check for stale lines and for too few judged
cells.

To project the time of every grid on a build, use this command:

```sh
DAGEIST_GRID_SAMPLE=20000 cargo test --offline --locked -p dageist-polars-fuzz --test grids \
  -- --include-ignored --nocapture --test-threads 1
```

`DAGEIST_GRID_THREADS` sets how many threads judge the cells (the cores of the machine, up to 8).
`DAGEIST_GRID_DEADLINE_SECS` sets how long a cell can take before the run ends and names it (60).
`DAGEIST_GRID_ALL=1` names every cell of a failure, instead of the first 80.

With `--nocapture`, each grid prints its tally. The tally shows the cells of each kind, what decided
them and the number of cells judged each second. It also shows what each axis leaves out and why,
and how a quick run thinned that axis. Then it shows how long the run took or a sample projects, and
how many cells each line names.

`DAGEIST_GRID_TALLY_DIR` writes the same tally to `<grid>.json` in the folder that it names. To show
that a change keeps or widens the coverage of a grid, run that grid before and after. Then compare
the two files.

With `DAGEIST_GRID_WORKER`, a run can also have the real worker judge the cells a second time. For
the procedure, see [how to hold a grid to the real worker](worker-parity.md). On its `second judge`
line, every grid reports how many cells the worker judged, or that the run skipped worker parity.

## Take The Lock For A Grid Command

One command runs several grids at the same time, and each grid judges its cells on several threads.
Thus, one command can use every core, and two commands together overload the machine. The worktrees
share one lock file, `tmp/grids.lock` of the main checkout. On macOS, `lockf` waits for this lock
and holds it until the command ends.

1. Build the test binaries without the lock.
2. Run the grids with the lock. If a timeout wraps the command, put the timeout after `lockf`. Then
   the wait for the lock does not count.

```sh
main="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
mkdir -p "$main/tmp"
cargo test --offline --locked -p dageist-polars-fuzz --test grids --no-run
DAGEIST_GRID_SCALE=quick lockf -k "$main/tmp/grids.lock" \
  cargo test --offline --locked -p dageist-polars-fuzz --test grids
```

## Write A Grid

A new grid lists no method, parameter, class, table or literal by hand. Some existing grids list
entry ids or classes by hand. For example, `group_keys.rs` (`CUM_SUM_CALLS`),
`named_and_indexed.rs`, `group.rs` and `kernels.rs` (`ROLLING_BY`) list entry ids, and
`horizontal.rs` and `gathering.rs` (`OF_EACH_DTYPE`) list classes. Each axis comes from the
framework and names what it leaves out, with the reason. The table gives the source of each axis:

| What varies | Where it comes from |
| --- | --- |
| The column a step runs on | `World::get().classes(name)` (one column of each class) or `columns(name)` (with the dtypes that no class stands for). `World::of(&[labels])` gives the table of a cell. |
| A literal | `literals::every_value()` (or `edge_integers`, `edge_floats`, `edge_strings`) and `literals::dtype_words()`. `literals::one_of(class)` and `null_of(class)` give one literal of a class. |
| A method, a parameter, a call | `axes::entries`, `expression_parameters`, `literal_parameters` (by role), `aggregates`, `not_aggregating`, `calls_that_do` (by what the tables say a call does), `calls_on`. `axes::call_of`, `filler` and `method_given` build them. |
| The context of an expression | `contexts::contexts(name)` or `step_contexts(name)`, and `contexts::at(context, expression, table)` |
| The options of a call | `axes::settings(entry, column)` |
| The order of two operands | `axes::orders(name)` |

1. Write a struct that derives `Default`. This struct is the point: it holds what each axis sets.
2. Make a `Grid::new(name)`. Add each axis with `.axis(choices, set)`. Narrow an axis with
   `keep_unless`, and do not use a shorter list. `keep_unless` names each choice that it drops, with
   the reason.

   The catalogue holds no axis for some forms, such as how a numeric literal stands in a condition
   or a struct. Such a form is a named case: a `Choices::of` of its own labelled shapes. Each shape
   holds what makes it a shape and not a call.
3. Keep every choice. A full run keeps every cell of the replaced grid, or more cells. A grid that
   grows takes longer to run. That time is the cost of its coverage.

   Say how a quick run thins a large axis, so that the run still meets every kind of choice. Use
   `thin(Scale::of_run(), every)` or `one_of_each(Scale::of_run(), rule, kind)`, or the run-scale
   axes `literals::values_of_run`, `literals::dtype_words_of_run`, `World::columns_of_run` and
   `axes::calls_of_run`. For an axis of the grid's own, use `literals::of_run`,
   `literals::words_of_run`, `literals::sign_and_dtype_of_integer` and `Column::dtype_group`.
4. Judge every cell with `grid.judge(|point| question.judge(build(point)))`. Here, `build` returns
   the `Case` of the point, or the words that say why the case cannot be built. The `Question` says
   which refusals answer it. Where the outcome depends on the rows (a strict cast of a value, a
   length, a panic), ask `Depth::Execution`. The module doc of
   [`judge.rs`](../../../../crates/dageist-polars/fuzz/src/judge.rs) says which cells the judge asks
   the rows and which it holds to schema resolution.

   For a step that the walk and Polars both allow, `Question::with_dtypes` also holds the walk's
   class at each location to Polars' dtype there. `Question::cannot_tell` says which words, in what
   the walk cannot tell, answer the question.

   The walk gives some items no expression. `Question::holding_none`, with `with_names` and
   `cannot_tell`, holds such an item to what Polars plans for it. If Polars plans a column for the
   item, the cell is one that the walk cannot tell, or its names differ. Otherwise the cell agrees
   where every other name of the step is the same.
5. Give `assert_agree` the cells that are known to differ, each as a `Known` line. Each line holds
   the pattern of its axes (`is`, `starts`, `one_of`, `contains_one_of`, `has_one_of`), the words of
   what was said (`saying` or `saying_one_of`) and a reason written for a reader. The cells that
   differ are of these kinds: the walk alone refuses, Polars alone refuses, the catalogue alone
   refuses, or the dtype differs. Every unbuildable cell and every cell set aside also gets a line.

   A line that several grids hold is `shared`. A line that names no cell fails as stale. A line that
   names an axis that the grid lacks also fails. Both checks skip a `shared` line.

   Fix each disagreement, or list it with its reason. File each one that you list. Before the fix,
   commit a failing grid test.

If Polars panics on a cell, the run does not crash. The panic is the answer of Polars, the outcome
`Polars panicked`. A line names this outcome with its reason. The module doc of
[`panics.rs`](../../../../crates/dageist-polars/fuzz/src/panics.rs) says how a panic is matched to
its cell.

A cell that is asked in process and does not finish names itself and stops the run, because a
thread cannot be stopped. If a cell can hang, ask it in a child process, as the next section
describes. As an alternative, build it as unbuildable with the reason `Polars never ends`. Then list
the cell.

If a grid asks its cells somewhere other than in the run itself, its tally says how. The tally gives
this on its `asked` line and as `asked` in its JSON. Both come from `Grid::asked`.

If the keys of a group by must equal what Polars gives when it makes them a column, a cell has a
`reference`. The `reference` is the select that makes the keys a column. A group by whose keys
differ from this column is `Wrong`: it gives values that Polars never wrote.

When a campaign finds a case that disagrees, reduce the case as
[the campaigns reference](campaigns.md) describes. Then add it to a grid. The value of the literal
of the case is a choice on the axis of the values. Widen the axis of each call, class or context
that the grid does not cross yet. Thus the grid holds the finding and each neighbour of it.

## Ask A Cell In A Child Process

Some cells end the process in which they are asked. The grids ask each such cell in a child
process.

The module doc of [`child.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/child.rs) says
how the child serves cells. It also says how the tally sorts a cell that ends the child or gets no
answer. `Cells::grid` builds a grid whose cells are asked in a child. The function
`grid_in_a_process_of_its_own` in
[`panic_support.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/panic_support.rs) builds a
grid that runs in full in a process of its own, with no panic hook.

The module doc of `child.rs` says which files mark such a grid. The module docs of
[`group_window.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/group_window.rs),
[`window_keys.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/window_keys.rs) and
[`struct_angle.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/struct_angle.rs) say why.

A function gives the tally of such a grid its `asked` words. A test fails a file that uses
`in_fresh_process` or `Cells::new` and also names `Grid::<` itself. The files `child.rs` and
`timezone.rs` are exceptions. The time zone grids run in a process of their own for the environment
of the zone policy. No cell of them ends or hangs a process.

## Ask Polars Only A Size You Have Counted

Some calls take their size from a count or a length. The
[catalogue skill](../../dageist-catalogue/SKILL.md#probe-polars-within-a-bound) says what a probe, a
grid or a test can ask Polars of such a call. The [rule for a guard](../SKILL.md#ask-polars) is in
the fuzz skill. The module doc of each guard of the harness holds its bounds:

- [`infer_length.rs`](../../../../crates/dageist-polars/fuzz/src/infer_length.rs) bounds the
  `infer_schema_length` of `scan_csv`, for which Polars reserves memory before it reads a line.
- [`constant_body.rs`](../../../../crates/dageist-polars/fuzz/src/constant_body.rs) holds back a
  constant body of `list.agg` that a group or a window evaluates, where Polars reads memory that
  nothing wrote or ends the process.
- [`sample.rs`](../../../../crates/dageist-polars/fuzz/src/sample.rs) bounds a sample with
  replacement, which draws all its values at once.
- [`range_size.rs`](../../../../crates/dageist-polars/fuzz/src/range_size.rs) bounds the ranges for
  each row, which make every list they are told to, and the ranges and repeats that stand in a
  body.
- [`repeat_size.rs`](../../../../crates/dageist-polars/fuzz/src/repeat_size.rs) bounds
  `repeat_by`, which makes a list as long as each row's count.
- [`shape_size.rs`](../../../../crates/dageist-polars/fuzz/src/shape_size.rs) bounds `reshape` and
  `hist`, which make the rows of a zero dimension and the bins before Polars refuses anything.
- [`extension.rs`](../../../../crates/dageist-polars/fuzz/src/extension.rs) bounds the count of
  `extend_constant`, which builds its column at once.
- [`zfill_width.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/zfill_width.rs) bounds the
  width of `str.zfill`. It counts the characters of a cell before it asks Polars.

A call in a body of a list, an array or a `cumulative_eval` runs once for each sub-list or element.
[`bodies.rs`](../../../../crates/dageist-polars/fuzz/src/bodies.rs) says how often, and the guards
of a size multiply by it.

A grid names each cell that a guard holds back as left out. It asks the same sizes where Polars
refuses them first.

The worker-parity run asks the real worker, which is built with the adapter feature `test-util` off.
In that run the guards of the harness apply, and the coarser bound of the builders is absent.

The grids of
[what Polars panics on](../../dageist-catalogue/references/polars-panics.md) ask Polars of a plan
without checks. They write this plan by hand in
[`panic_support.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/panic_support.rs). The plan
of the engine contains the checks, and the asker of the harness builds through the same functions.
These grids run like the others:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids zfill_width
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids repeat_count
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids group_keys
```

The worker of the engine starts with settings for the memory that a query can take and the threads
that it can use. Polars bounds its own memory by them. No grid decides these settings.
