# Hold A Grid To The Real Worker

The grids hold the engine to Polars in this process. The application runs the
engine in a separate worker process, over pipes, with Parquet files for tables.

This worker can also judge the cells of a grid a second time
([`parity.rs`](../../../../crates/dageist-polars/fuzz/src/parity.rs)). It runs
the whole document of each cell. The check holds the worker to the in-process
engine on the same document. For every step, it compares the report, each
refusal with its words and the kept rows. It also compares the preview of the
last one.

A difference is the outcome `the worker differs`. If the worker answers that
Polars panicked on a cell, the outcome is `Polars panicked`. If the worker ends
on a cell, the outcome is `the worker ended`. If the worker does not answer a
cell in time, the outcome is `Polars did not answer`. A grid fixes each of
these, or names it with a `Known` line, as for any other outcome.

No change requires a run through the worker. Run the check on request.

**Which grids have it.** Of the 82 grids, 57 give the document of each cell to
the worker. If a grid judges its cells with `Question::judge`, it has the check
without code of its own. The rest of the 57 judge their cells themselves. These
get the check from `parity::second_judge`. Some call it through `with_worker` in
the `panic_support` module, as `lookup-without-dtype` does. Others call it from
their own code, as `list-and-array-methods-in-select` does.

The other 25 grids do not have the check. When a run asks for the worker, the
tally of each of them says `worker parity: not wired into this grid`. For 22 of
them, the reason is that they do not run the document. Some never build one.
They ask the engine by hand about a slice, a count, time zone names, join keys
taken apart, a shift's fill or a window's value.

The grids of the ranges and the column slices do build documents that select.
But they compare the walk with Polars' acceptance of a slice or a count. They do
not run their rows. Thus the worker would get a document that makes a range that
no one has counted. These 22 grids are `column-direct-cuts`, `datetime-edges`,
`durations-strings`, `join-keys-plan`, `range-column-expression-cuts`,
`range-counts-literals`, `range-direct-cuts`, `range-foldable-chain-cuts`,
`range-intrinsic-refusals`, `range-literal-expression-cuts`,
`range-ordinary-chain-cuts`, `range-parameter-contexts`, `range-literal-counts`,
`taken-scalar-parameters`, `taken-shift-fill`, `taken-window`,
`timezone-names-bypass`, `timezone-names-validated`, `timezone-offsets-bypass`,
`timezone-offsets-decorated-bypass`, `timezone-offsets-decorated-validated` and
`timezone-offsets-validated`.

For the other three, `group-window`, `group-window-having` and `window-keys`,
the reason is that they ask every cell in a child process. They do this because
a cell can end the process that asks it. The shared worker must not get a cell
of that kind.

Build the worker and the grid test binary in the `measure` profile. This
profile builds Polars as its release runs. Set `DAGEIST_GRID_WORKER` to the
absolute path of the worker. A run asks for the worker through this variable.
These commands use Cargo's default target directory. With a different one, the
worker is `measure/dageist-polars-engine` under it:

```sh
pisct run --timeout-seconds 3600 -- cargo build --offline --locked \
  --profile measure -p dageist-polars --bin dageist-polars-engine
worker="$PWD/target/measure/dageist-polars-engine"
DAGEIST_GRID_WORKER="$worker" DAGEIST_GRID_SAMPLE=1500 pisct run --timeout-seconds 1800 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test grids
```

The grids name every cell in this profile as they do in a debug build. An
outcome that only a release build of Polars gives has a `Known` line under
`cfg!(not(debug_assertions))`. One that only a debug build gives has its line
under `cfg!(debug_assertions)`. If the keys of `group-window` make more groups
than the table has rows, Polars reads outside its memory. Thus what it does
there depends on the profile and on the run. The grid holds only that the engine
refuses the cell.

To judge every cell with the worker takes too long. Thus the run chooses which
of them the worker judges. The measurement of the cost of the sample used a
machine with eight cores and no other load. It covered every grid of the suite
at the time of writing. The grids of windows in a group by ask each cell in a
child process, and the sample does not thin them. Thus they take most of the
time of a sampled run:

| Run | Cells given to the worker | In process only | With the worker |
| --- | --- | --- | --- |
| `DAGEIST_GRID_SAMPLE=1500`, the 81 tests that are not ignored, 77 grids | about 52,900 of 69,800 judged | 28 s | 36 s |
| `DAGEIST_GRID_SAMPLE=6000` with the 6 ignored tests, 82 grids | about 221,800 of 296,200 judged | 167 s | 198 s |
| `DAGEIST_GRID_SCALE=quick` | about 2.25 million | 76 s | about 95 min, from the cost of a cell: a run was stopped after 12 min with 22 of the 73 grids done |
| every cell | about 26.7 million | 885 s, the grids' test target in the debug profile | about 17 h, from the same cost, not run whole |

The table was measured before the five grids that ask the rows of every cell ran
with the rest. Those five add about 1.3 million cells at quick scale.

Of the cells that a run judges, the worker gets all except two sets. The first
set comes from the 25 grids above. The second holds each cell with a table that
does not come back from Parquet as it went.

With the worker, a cell takes about 20 milliseconds of the time of a thread. In
this process, Polars takes from a fraction of a millisecond to a few. The
difference has two causes. The worker adds a round trip over pipes and a Parquet
scan. Also, the threads of a grid share one worker.

Thus a run of every cell through the worker takes about seventeen hours. At
quick scale, it takes about an hour and a half. Use a sampled run. The tally of
each grid says which cells the worker judged.

`DAGEIST_GRID_WORKER_EVERY=<n>` gives the worker one in `n` of the cells that
the run judges. The variable selects them by a hash of their documents. Thus a
run gives the worker the same cells at any number of threads. If a run is large
for another reason, use this variable to give the worker a share of it. An
example is a run with `DAGEIST_GRID_SAMPLE` unset.

The tally of every grid says what happened to each cell that it judged. With
`--nocapture`, the line `second judge` shows this. The `second_judge` object of
the file in `DAGEIST_GRID_TALLY_DIR` holds the same entries:

- `the worker judged <n>`: the worker gave the same answer as the in-process
  engine. In a sampled run, the sample chose these cells.
- `the worker judged, its rows in another order where a group by or a join keeps none <n>`:
  the same answer, but the whole rows of a table are in another order, and no
  `maintain_order` holds that order. One run of Polars gives this order, and
  the next does not.
- `the worker judged, its values in another order where a call gives them in none <n>`:
  the same answer, but a call gave the values of a column in another order.
  This call is `mode` or `unique` without `maintain_order`, `value_counts`
  without `sort`, `top_k` or `bottom_k`. This applies only to the columns that
  the call feeds.
- `the worker judged, its rows in another order where a sort leaves rows that tie, or keys it cannot read, in any <n>`:
  the same answer, but the rows of a sort that tie on its keys are in another
  order. Without `maintain_order`, a sort can change the order of these rows.
  If a key of the sort is an expression, the rows can be in any order. The
  reason is that a comparison reads an order only from keys that are columns of
  the output. Where the keys of a sort are columns, this comparison holds their
  order.
- `the worker judged, its values unchecked where a call gives them in no fixed order <n>`:
  the same answer, except in values that a preview shows in part, or from which
  a call picks some. They differ between two runs of one engine. The
  comparison holds every other order: of a filter, a slice, the keys of a sort
  or a column that no such call feeds.
- `worker parity skipped: DAGEIST_GRID_WORKER is not set <n>`: the run did not
  ask for the worker.
- `worker parity: not wired into this grid <n>`: the run asked for the worker,
  and the grid is one of the 25 grids above.
- `worker parity skipped: the cell is not in the sample of DAGEIST_GRID_WORKER_EVERY <n>`,
  `a table of the cell does not come back from Parquet as it went <n>` and
  `Polars or the walk panicked on the cell <n>`: the run did not give the cell
  to the worker. Each entry gives the reason.
- `the worker answered that Polars panicked <n>`, `the worker ended <n>` and
  `the worker did not answer in time <n>`: the outcomes `Polars panicked`,
  `the worker ended` and `Polars did not answer`. The list below describes
  them.
- `the worker was started again for the cell <n>`, under `notes`: the number of
  workers that the run started in place of one that ended.

**A cell that makes the worker panic, end or hang has an outcome that a `Known`
line can name.** Some expressions make Polars panic or crash on every value.
The task of the walk is to refuse such an expression by a rule, so that the
engine never asks Polars about it. The walk does not refuse some of these
expressions yet, and the explanation lists them.

A value can make a valid expression fail, for example a date after the range
that a `Date` holds. The walk does not refuse such a value. The reason is that
the failure comes from the value, not from the expression. Because the
application meets what such a value does in the worker, this behaviour is the
outcome of the cell. The tally counts these outcomes:

- `Polars panicked`: the worker caught a panic of Polars at the question that
  caused it. The worker answered that question with the typed failure "Polars
  panicked". The answer holds the message and the location of the panic. Then
  the worker stops, and the client and the run each start another worker. The
  client asks the calls that ran beside that question again, so no other cell
  fails because of the panic. A panic in process that Polars catches on one of
  its own threads also has this outcome, as the text below describes.
- `the worker ended`: the worker ended because of an abort, a fault, the end of
  its allowed memory, or a panic that it cannot answer. The outcome keeps how
  the worker ended: its status, and the location and the message of a panic.
  The code reads these two from what the worker printed. A panic belongs to
  Polars only where its location is inside `vendor/polars`. A panic in
  dageist's own code is instead a difference that shows what the worker said.
- `Polars did not answer`: a request had 30 seconds, and the worker did not
  answer in that time. So the client retired the worker, and the run continued
  with its replacement. The words of this outcome are "Polars did not answer in
  30 seconds".

When a value causes one of these outcomes, a grid names the cell with a `Known`
line. The reason in that line is true for the value. A failure on every value
of an expression is a difference that a rule of the walk is written for. A line
for such a failure is a gap, which says that the walk does not refuse the
expression yet. The tally counts the outcome with the others.

Polars or the walk panicked on some cells in this process. The worker can also
end on them. So the run gives each of them to the worker as its only work at
that time. The threads of a grid share one worker. If one cell ends the worker,
the others in progress at that moment stop too. The run gives each of them
again to the replacement worker, as its only work.

If the first judge saw a cell panic, the cell keeps its outcome. The tally says
what the worker did with that cell:
`the worker answered that Polars panicked, on a cell Polars panicked on in process`,
`the worker ended on a panic of Polars, on a cell Polars panicked on in process`
or `the worker answered a cell that panicked in process`. If the worker ended in
another way, or did not answer, that is the outcome of the cell with the worker.

**A panic in process.** A panic of Polars that unwinds to the thread that asked
gives the cell the outcome `Polars panicked`. Polars can also catch a panic on
a thread of its own and turn it into an error, which reads as a refusal. That
panic gives the same outcome.

The test process installs a hook, `panics::install` of the harness. This hook
records each panic raised in the code that Polars is built from or calls. The
hook does not record a panic raised in the source of this repository. It then
passes every panic to the hook that was installed before it. Thus the report
that diagnoses a bug of the harness is printed as before.

A panic raised in the source of this repository is a fault of the harness or of
the walk. No outcome of a cell reports this fault.

Polars raises two panics on purpose and recovers from them. The first is the
unimplemented node of its lazy engine, which Polars answers with a run of the
plan in memory. The second is the abort that Polars raises to stop a query.
Neither counts as a panic of Polars.

A judge asks Polars through `panics::watch`, which finds the cell that a panic
belongs to. A panic raised on the thread that asked belongs to the cell that
asked. A panic raised on another thread can come from any ask in progress at
that moment. It can also come from a use of Polars that no ask names, such as
the walk of a cell judged beside it. For a panic on another thread, the cell
asks again two times, with no other cell asking. The cell is held to the panic
only if the panic comes each time.

Each run of the engine in process through `with_engine` is a use of Polars that
no ask names. The walk of a cell is an example. The harness holds each such run
`panics::beside` the asks. Thus a repeated ask runs while no such use is in
progress. A grid that uses Polars in another way holds that use `beside` the
asks too.

The judge of a grid built from the framework's `Question` asks in this way, and
so do the grids of `panic_support`. A grid that judges its cells otherwise keeps
its own response to a panic.

**A known answer after a panic.** A panic can break the state that Polars
shares. A panic of a task of its streaming executor is one case. After this
panic, the executor cannot run the queries that follow.

After a cell on which Polars panicked, `watch` asks each engine a fixed
question. `panics.rs` holds the answers. The engines are the in-memory engine
and the streaming engine of Polars, and the engine of dageist's own questions
about literals. The question to Polars is a group by of three rows, summed by
its key. The question to the engine of dageist is the dtype of the literal 1.

If an answer differs, the judge panics. The framework then stops the run, and
no thread takes another cell. The failure names the grid and the cell after
which the state of Polars broke. Thus no later cell is judged on a broken
Polars.

The framework has no hook at the end of a run, so the run leaves its worker
running. The worker ends with the test binary, as a child whose pipes close. A
run removes the folders of tables that earlier runs left, after these folders
are a day old.

A request to the worker has a deadline of 30 seconds. If the worker does not
answer in that time, the client retires it. The outcome of the cell is then
`Polars did not answer`. Thus a hang of the worker is an outcome, and the run
continues.

The grid also has its own deadline for a cell (`DAGEIST_GRID_DEADLINE_SECS`, 60
seconds). This deadline ends the process with the name of the cell only if the
whole turn of that cell takes longer. That turn includes the wait for the
worker among the threads. A grid that runs in process keeps that deadline as
the bound of the run, because a thread of the process cannot be stopped. The
crash grids of the engine's refusals use a child process of their own.

The parity code has tests that run without a built worker. These tests build the
error of a worker that ended, from the output it printed and from its status.

First, they hold how each end is classed: a panic inside `vendor/polars`, a
panic outside it, or another status, which is no panic. Second, they hold how
some cells become an outcome or a plain difference. Each of these cells was
asked of the worker alone. On such a cell, the worker answered a panic, ended or
did not answer. Third, they hold the order logic against its cases.

In these cases, a pinned `maintain_order` or `sort` is held. The order of a
filter, a slice and the keys of a sort is held too. Whole rows are compared.

The rows or values of a call given no order are free under two conditions.
First, the call is at its default. Second, these rows or values are in the
columns that the call feeds. If either condition fails, their order is held.

One test of the framework checks that a cell that panics Polars in the worker is
answered as a panic. The same test checks that the worker then serves the next
cell. This test needs the real worker, which finishes after the panic, and the
run starts it again.

The test is ignored. If a run names no worker, the test fails. This command
runs the test:

```sh
DAGEIST_GRID_WORKER="$worker" pisct run --timeout-seconds 600 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test framework -- --ignored \
  a_cell_that_panics_polars_in_the_worker_is_answered_as_a_panic_and_the_next_cell_is_served
```

On Windows, the tests that run a shell script as a worker use a PowerShell
script instead.

To run one grid through the worker, name the grid as the test of its file. To
see its tally, add `--nocapture`:

```sh
DAGEIST_GRID_WORKER="$worker" DAGEIST_GRID_SCALE=quick pisct run --timeout-seconds 600 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test grids \
  literal::a_frame_slice_with_or_without_a_length_takes_an_offset_as_polars_does \
  -- --exact --nocapture
```

The [grid procedure](grids.md) explains the rest of the tally and the thinning.
