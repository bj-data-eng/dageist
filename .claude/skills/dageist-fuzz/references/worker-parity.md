# Hold A Grid To The Real Worker

The grids hold the engine to Polars in this process. The application does not run the engine in its own process:
it runs it in a worker, over pipes, with Parquet files for tables. A grid's cells can also be judged a second
time by that worker ([`parity.rs`](../../../../crates/dageist-polars/fuzz/src/parity.rs)). The worker runs the cell's
whole document, and what it says is held to what the in-process engine says of the same document: the report of
every step, each refusal with its words, the rows each step keeps and the preview of the last. A difference is the
outcome `the worker differs`; a cell on which the worker answers that Polars panicked is `Polars panicked`, one on
which it ends is `the worker ended` and one it does not answer in time is `Polars did not answer`; a grid fixes
each or names it with a `Known` line like any other. The check is optional, run on request: no change requires a
run through the worker.

**Which grids have it.** 57 of the 82 grids give the worker the document of each cell: every grid whose cells are
judged by `Question::judge` has it with no code of its own, and the grids that judge their cells themselves have it
through `with_worker` in the grids' `panic_support` module, the lookup grid among them. 25 grids have none, and their
tally says `worker parity: not wired into this grid` when the run asks for the worker. For 22 of them the reason is
that they do not run the document. Some never build one: they ask the engine of a slice or a count by hand, the names
of a time zone, a join's keys taken apart, a shift's fill or a window's value. The grids of the ranges and the
column slices do build documents that select, and still compare the walk with Polars' acceptance of a slice or a count
without running their rows, so that the worker would be given a document that makes a range no one has counted. The 22
are `column-direct-cuts`, `datetime-edges`, `durations-strings`, `join-keys-plan`, `range-column-expression-cuts`,
`range-counts-literals`, `range-direct-cuts`, `range-foldable-chain-cuts`, `range-intrinsic-refusals`,
`range-literal-expression-cuts`, `range-ordinary-chain-cuts`, `range-parameter-contexts`, `range-literal-counts`,
`taken-scalar-parameters`, `taken-shift-fill`, `taken-window`, `timezone-names-bypass`,
`timezone-names-validated`, `timezone-offsets-bypass`, `timezone-offsets-decorated-bypass`,
`timezone-offsets-decorated-validated` and `timezone-offsets-validated`. For the other three, `group-window`,
`group-window-having` and `window-keys`, the reason is that each cell is asked in a child process, because a cell may
end the process it is asked in, which the shared worker must not be given.

Build the worker and the grid test binary in the `measure` profile, which builds Polars as its release runs, and
name the worker by its absolute path with `DAGEIST_GRID_WORKER`, which is what asks for it. These commands use
Cargo's default target directory; with another, the worker is `measure/dageist-polars-engine` under it:

```sh
pisct run --timeout-seconds 3600 -- cargo build --offline --locked \
  --profile measure -p dageist-polars --bin dageist-polars-engine
worker="$PWD/target/measure/dageist-polars-engine"
DAGEIST_GRID_WORKER="$worker" DAGEIST_GRID_SAMPLE=1500 pisct run --timeout-seconds 1800 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test grids
```

In this profile two tests of `group-window` fail with or without the worker, on cells where the keys make more
groups than the table has rows, which the engine refuses: whether Polars ends there depends on the profile, and
[#354](https://github.com/bj-data-eng/dageist/issues/354) tracks it. Every other cell is named in this profile as
it is in a debug build: an outcome only a release build of Polars gives has a `Known` line under
`cfg!(not(debug_assertions))`, as one only a debug build gives has one under `cfg!(debug_assertions)`.

Every cell would take too long, so the run chooses which cells the worker judges. What the sample costs was
measured on a machine with eight cores that nothing else was using, over every grid of the suite at the time of
writing. The grids of windows in a group by ask each cell in a child process and are not thinned by the sample, so
most of the time of a sampled run is theirs:

| Run | Cells given to the worker | In process only | With the worker |
| --- | --- | --- | --- |
| `DAGEIST_GRID_SAMPLE=1500`, the 81 tests that are not ignored, 77 grids | about 52,900 of 69,800 judged | 28 s | 36 s |
| `DAGEIST_GRID_SAMPLE=6000` with the 6 ignored tests, 82 grids | about 221,800 of 296,200 judged | 167 s | 198 s |
| `DAGEIST_GRID_SCALE=quick` | about 2.25 million | 76 s | about 95 min, from the cost of a cell: a run was stopped after 12 min with 22 of the 73 grids done |
| every cell | about 26.7 million | 885 s, the grids' test target in the debug profile | about 17 h, from the same cost, not run whole |

The table was measured before the five grids that ask the rows of every cell ran with the rest, which add about
1.3 million cells at quick scale.

The cells the worker is not given are those of the 25 grids with no parity, and the cells a table of which does not
come back from Parquet as it went.

A cell takes about 20 milliseconds of a thread's time with the worker, where Polars in this process takes from a
fraction of a millisecond to a few, since the worker's share is a round trip over pipes and a Parquet scan and the
threads of a grid share one worker. So a run of every cell through the worker is about seventeen hours, the quick
scale about an hour and a half, and the sample is the run to use; the tally of each grid says which cells the
worker judged. `DAGEIST_GRID_WORKER_EVERY=<n>` gives the worker one cell in `n` of the cells the run judges,
chosen by a hash of the cell's document, so a run gives it the same cells at any number of threads; use it to put
the worker on a share of a run that is large for another reason, such as one with `DAGEIST_GRID_SAMPLE` unset.

The tally of every grid says what became of each cell it judged, on the line `second judge`, with
`--nocapture` and in the `second_judge` object of `DAGEIST_GRID_TALLY_DIR`'s file:

- `the worker judged <n>`: the worker's answer was the in-process engine's, for the cells of a sampled run the
  sample chose.
- `the worker judged, its rows in another order where a group by or a join keeps none <n>`: the same, with the
  whole rows of a table that no `maintain_order` holds in another order, which one run of Polars gives and the
  next does not.
- `the worker judged, its values in another order where a call gives them in none <n>`: the same, with the values
  of a column that `mode` or `unique` without `maintain_order`, `value_counts` without `sort`, `top_k` or
  `bottom_k` give in another order, in the columns the call feeds and no other.
- `the worker judged, its rows in another order where a sort leaves rows that tie, or keys it cannot read, in any <n>`:
  the same, with the rows of a sort that tie on its keys in another order, which a sort not given `maintain_order`
  does not keep, and, where a key of the sort is an expression, with the rows in any order, since a comparison
  reads no order from a key that is no column of the output. The order of a sort's keys is held where they are
  columns.
- `the worker judged, its values unchecked where a call gives them in no fixed order <n>`: the same in everything
  but values that a preview shows only some of, or a call picks of, which differ between two runs of one engine.
  Every other order, of a filter, a slice, the keys of a sort or a column no such call feeds, is held.
- `worker parity skipped: DAGEIST_GRID_WORKER is not set <n>`: the run did not ask.
- `worker parity: not wired into this grid <n>`: the run asked, and the grid is one of the 25 above.
- `worker parity skipped: the cell is not in the sample of DAGEIST_GRID_WORKER_EVERY <n>`, `a table of the cell
  does not come back from Parquet as it went <n>` and `Polars or the walk panicked on the cell <n>`: the cell was
  not given to the worker, and why.
- `the worker answered that Polars panicked <n>`, `the worker ended <n>` and `the worker did not answer in time
  <n>`: the outcomes `Polars panicked`, `the worker ended` and `Polars did not answer`, below.
- `the worker was started again for the cell <n>`, under `notes`: how many workers the run started in place of
  one that ended.

**A cell that panics, ends or hangs the worker has an outcome, which a `Known` line may name.** The walk is to
refuse an expression that makes Polars panic or crash whatever its values, by a rule, so that the engine never asks
Polars of it; some such expressions are not refused yet, and the explanation lists them. It does not refuse a value that makes an
otherwise valid expression fail, a date past the dates a `Date` holds for one, since the failure follows from the value
and not from the expression. What such a value does in the worker is what the application meets, so it is the cell's outcome,
and the tally counts it:

- `Polars panicked`: the worker caught a panic of Polars at the question that set it off and answered it as the typed
  failure "Polars panicked", with the panic's message and where it was raised. It finishes after the answer and the
  client starts another, which the run does too, and the calls that were running beside it are asked again by the
  client, so no other cell fails for it. A panic in process that Polars catches on a thread of its own is this outcome
  too: see below.
- `the worker ended`: an abort, a fault, the end of the memory the worker is allowed, or a panic it cannot answer
  ended it. The outcome keeps how: the status, and the location and message of a panic, which the code reads from what the
  worker printed. It is a panic of Polars only where the location is inside `vendor/polars`; a panic of dageist's own
  code is not told as one, and is a difference that says what the worker said.
- `Polars did not answer`: a request had 30 seconds and the worker did not answer, so the client retired it and the
  run went on with the worker that replaced it. The words are "Polars did not answer in 30 seconds".

A grid names a cell with one of these, as a value sets it off, with a `Known` line whose reason is true of the value:
a failure on every value of an expression is a difference that a rule of the walk is written for, and a line for it is a
gap that says the walk does not refuse it yet. The tally counts the outcome beside the others.

A cell on which Polars or the walk panicked in this process is given to the worker alone, since the worker may end on
it. The threads of a grid share one worker, so a cell that ends it takes the cells being answered at that moment
with it: each is given again, to the worker that replaces it, with no other cell beside it. A cell the first judge saw
panic keeps its outcome, and the tally says what the worker did of it: `the worker answered that Polars panicked, on a
cell Polars panicked on in process`, `the worker ended on a panic of Polars, on a cell Polars panicked on in process`
or `the worker answered a cell that panicked in process`; a worker that ended in another way, or did not answer, is the
outcome the cell has with the worker.

**A panic in process.** A panic of Polars that unwinds to the thread that asked is the cell's outcome `Polars
panicked`, and so is one that Polars catches on a thread of its own and turns into an error, which reads as a refusal.
The test process installs a hook, `panics::install` of the harness, that records each panic raised in what Polars is
built from or calls, and passes it on to the hook that was installed before it, so the report that diagnoses a bug of the
harness is printed as it was. A panic raised in this repository's own source is a fault of the harness or of the walk,
which no cell's outcome says, and is not recorded; the two panics Polars raises on purpose and recovers from, its lazy
engine's unimplemented node that it answers by running the plan in memory and the abort it raises to stop a query, are
not Polars' panics. A judge asks Polars through `panics::watch`, which says which cell a panic belongs to: one raised
on the thread that asked is that cell's; one raised on another thread may be any asking at that moment, or a use of
Polars that no ask names, such as the walk of a cell judged beside it, so the cell asks again, twice, with no other cell
asking, and is held to the panic only where it comes each time. A use of Polars that no ask names, each run of the
engine in process through `with_engine`, such as the walk of a cell, is held `panics::beside` the asks, so that an ask
asked again is asked when none is going on, and a grid that uses Polars by another way holds it `beside` too. The judge of a grid built from the framework's `Question` and the grids of `panic_support`
ask this way; a grid that judges its cells another way keeps what it does of a panic.

**A known answer after a panic.** A panic can leave what Polars shares broken: a panic of one of its streaming
executor's tasks leaves it unable to run the queries after it. After a cell on which Polars panicked, `watch` asks a
fixed question whose answer is written in `panics.rs`, in the memory engine and the streaming engine of Polars and in
the engine of dageist's own questions about literals, which are a group by of three rows, summed by its key, and the
dtype of the literal 1. Where an answer differs, the judge panics, the framework stops the run, no thread takes
another cell, and the failure names the grid and the cell after which Polars' state broke, so no later cell is judged
on a broken Polars.

The framework has no hook at the end of a run, so the run does not shut its worker down: the worker ends with the
test binary, as a child whose pipes close, and a run removes the folders of tables that earlier runs left once they
are a day old. A request to the worker has 30 seconds. A worker that does not answer in that time is retired by the
client, and its cell is `Polars did not answer`, so a hang of the worker is an outcome and the run goes on. The grid's
own deadline for a cell (`DAGEIST_GRID_DEADLINE_SECS`, 60 seconds) ends the process with the cell's name only where
the whole turn of a cell, which waits for the worker's turn among the threads, takes longer; a grid run in process keeps
that deadline as the bound of the run, since a thread of the process cannot be stopped. The crash grids of the engine's
refusals use a child process of their own.

The parity code has tests that need no built worker: they build the error a worker that ended gives, from the
output it printed and its status, and hold how each end is classed (a panic inside `vendor/polars`, a panic outside it
and another status, which is no panic), how a cell the worker answered a panic on, ended on or did not answer alone
becomes an outcome or a plain difference, and the order logic against its cases (a pinned `maintain_order` or `sort` is held, a filter, a slice and the keys of a sort are held, whole rows are compared, and the rows or values of a call given no order are free only where the
call is at its default and only in the columns it feeds). The framework's test that a cell that panics Polars in the worker is
answered as a panic, and that the worker serves the next cell, needs the real worker, which finishes after the panic and
the run starts again. It is ignored, and fails where it is run with no worker named, so a run that names none cannot pass it:

```sh
DAGEIST_GRID_WORKER="$worker" pisct run --timeout-seconds 600 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test framework -- --ignored \
  a_cell_that_panics_polars_in_the_worker_is_answered_as_a_panic_and_the_next_cell_is_served
```

On Windows, the tests that run a shell script as a worker run a PowerShell script instead.

To run one grid through the worker, name it as the test of its file; to see its tally, add `--nocapture`:

```sh
DAGEIST_GRID_WORKER="$worker" DAGEIST_GRID_SCALE=quick pisct run --timeout-seconds 600 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test grids \
  literal::a_frame_slice_with_or_without_a_length_takes_an_offset_as_polars_does \
  -- --exact --nocapture
```

The [grid procedure](grids.md) explains the rest of the tally and the thinning.
