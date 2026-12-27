# Hold A Grid To The Real Worker

The grids hold the engine to Polars in this process. The application runs the engine in a separate
worker process, over pipes, with Parquet files for tables.

This worker can also judge the cells of a grid a second time. The module doc of
[`parity.rs`](../../../../crates/dageist-polars/fuzz/src/parity.rs) says what the check compares,
how it classes the end of a worker and which orders it accepts. No change requires a run through the
worker. Run the check on request.

## Which Grids Have The Check

The generated page [grids](../../../../docs/reference/grids.md) gives the count of wired grids and
says which grids have the check. The module doc of `parity.rs` says how a grid gets the check and
why each kind of grid is unwired. The tally of an unwired grid says
`worker parity: not wired into this grid`.

## Run The Check

Build the worker and the grid test binary in the `measure` profile. This profile builds Polars as
its release runs. Set `DAGEIST_GRID_WORKER` to the absolute path of the worker. A run asks for the
worker through this variable. Run each grid command below with [the
lock](grids.md#take-the-lock-for-a-grid-command). These commands use Cargo's default target
directory. With a different one, the worker is `measure/dageist-polars-engine` under it:

```sh
pisct run --timeout-seconds 3600 -- cargo build --offline --locked \
  --profile measure -p dageist-polars --bin dageist-polars-engine
worker="$PWD/target/measure/dageist-polars-engine"
DAGEIST_GRID_WORKER="$worker" DAGEIST_GRID_SAMPLE=1500 pisct run --timeout-seconds 1800 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test grids
```

A cell takes much longer with the worker than in process. The worker adds a round trip over pipes
and a Parquet scan, and the threads of a grid share one worker. Thus a run of every cell through the
worker takes many hours. Use a sampled run, and read the tally of each grid to see which cells the
worker judged.

`DAGEIST_GRID_WORKER_EVERY=<n>` gives the worker one cell in `n`. Use it if a run is large for a
reason other than the sample, such as a run with `DAGEIST_GRID_SAMPLE` unset. The module doc of
`parity.rs` says how the run chooses these cells.

To run one grid through the worker, name the grid as the test of its file. To see its tally, add
`--nocapture`:

```sh
DAGEIST_GRID_WORKER="$worker" DAGEIST_GRID_SCALE=quick pisct run --timeout-seconds 600 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test grids \
  literal::a_frame_slice_with_or_without_a_length_takes_an_offset_as_polars_does \
  -- --exact --nocapture
```

One test of the framework checks that a cell that panics Polars in the worker is answered as a
panic. The same test checks that the worker then serves the next cell. The test needs the real
worker, so it is ignored, and it fails if the run names no worker. This command runs it:

```sh
DAGEIST_GRID_WORKER="$worker" pisct run --timeout-seconds 600 -- \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test framework -- --ignored \
  a_cell_that_panics_polars_in_the_worker_is_answered_as_a_panic_and_the_next_cell_is_served
```

## Read The Tally

With `--nocapture`, the line `second judge` of each grid says what happened to each cell that the
grid judged. The `second_judge` object of the file in `DAGEIST_GRID_TALLY_DIR` holds the same
entries. The constants at the top of
[`parity.rs`](../../../../crates/dageist-polars/fuzz/src/parity.rs) hold the words of each entry and
say what it counts. The entries fall into these groups:

- **The worker judged the cell.** The worker gave the same answer as the in-process engine. Some
  entries add that a group by, a join, a sort or a call gave rows or values in another order. These
  entries name the call that sets the order free. A step that holds an order, such as a pinned
  `maintain_order` or a `sort` with keys that are columns, is compared in that order.
- **The run did not give the cell to the worker.** Each entry gives one reason. The module doc of
  `parity.rs` lists these reasons.
- **Polars or the walk panicked on the cell in process.** The run gives such a cell to the worker
  alone. The entries `CRASHED_PANICKS_TOO`, `CRASHED_ENDS_ON_POLARS` and `CRASHED_ANSWERS` say what
  the worker did.
- **The grid is not wired.** The run asked for the worker, and the grid has no check.
- **The worker ended or panicked.** These entries give the outcomes `Polars panicked`, `the worker
  ended` and `Polars did not answer`.

The entry `the worker was started again for the cell` is under `notes`. It counts the workers that
the run started in place of one that ended.

## Name An Outcome Of The Worker

A cell that makes the worker panic, end or hang has an outcome that a `Known` line can name. The
section "Cells that panic, end or hang the worker" in the module doc of
[`parity.rs`](../../../../crates/dageist-polars/fuzz/src/parity.rs) describes each outcome and the
answer of the run.

The reference [what Polars panics on](../../dageist-catalogue/references/polars-panics.md) lists the
calls that the engine refuses because they make Polars panic or crash. A `Known` line for an
expression that the walk does not refuse yet is a gap. The module doc of
[`group_window.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/group_window.rs) says what
its grid holds of a cell that Polars reads outside its memory.

The [grid procedure](grids.md) explains the rest of the tally and the thinning.
