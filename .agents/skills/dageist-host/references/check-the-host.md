# Check The Host

The repository guide lists the commands that check the host. This reference says
what each check covers and how to run the checks that need more than a command.

## What The Host Tests Cover

- **Command tests.** These tests send each command through Tauri's IPC layer
  on its mock runtime. They open no window. They hold the views of the commands,
  the limits of a request, the error kinds and the figures that the host writes
  as strings.
- **Node and document tests.** These tests run the commands of a transform on
  the timing corpus in
  [crates/dageist-test-support/corpus/timing](../../../../crates/dageist-test-support/corpus/timing).
  The expected values are written by hand.
- **Snapshot tests.** Each test compares what a command returns with a fixture
  in `ui/packages/host/fixtures/`. The
  [host snapshots page](../../../../docs/reference/host-snapshots.md) lists each
  test, its files and its refresh command.
- **Request tests.** These tests read the requests that the view sends, from
  `ui/packages/host/fixtures/requests.json`. The bridge reads each request with
  the types that serve it. Tauri ignores an argument that a command does not
  read, so another test requires that each command reads each argument by its
  name. Serde ignores a field that the view adds to a variant without fields,
  such as `hole`, so no test of the host finds that field. The
  [host snapshots page](../../../../docs/reference/host-snapshots.md#requests-of-the-view)
  lists the tests.
- **Bridge tests.** The tests in
  [bridge/tests.rs](../../../../crates/dageist-tauri/src/bridge/tests.rs) send
  requests as bytes to the handling of the bridge. Some tests use a socket on a
  loopback port. They hold each refusal that the module comment of
  [bridge.rs](../../../../crates/dageist-tauri/src/bridge.rs) lists. Tauri stays
  stopped, and the tests serve a small sample from a temporary folder.
- **Dispatch tests.**
  [worker_dispatch.rs](../../../../crates/dageist-tauri/tests/worker_dispatch.rs)
  runs the real host executable. With `embedded-polars`, `dageist engine polars`
  enters the embedded worker. Without the feature, the same arguments name the
  external worker and `DAGEIST_POLARS_ENGINE`, and a relative override is
  refused. Other spellings get the ordinary usage.

## Check The Host Through A Real Worker

The tests above give the host the in-process adapter. Only
[real_worker.rs](../../../../crates/dageist-tauri/tests/real_worker.rs) goes
through the engine client and a worker process, as the application runs. It
serves the sample workspace through the worker that the host starts for itself.
Run the test with the `embedded-polars` feature, as the repository guide shows.

The first run builds Polars into the host and takes long, so run it under
`pisct run --timeout-seconds 3600`. Later runs take a few seconds.

The test finds its worker without a variable. With the feature, the host starts
itself as `dageist engine polars` and talks to that child over pipes, as a
release does. Cargo builds the host for an integration test. Cargo gives the
test the path of the host as `CARGO_BIN_EXE_dageist`. The worker is therefore
the one that this build holds, with the features that the test asked for, and
never a stale one. A worker found through `DAGEIST_POLARS_ENGINE` or beside the
host is a separate build, which the test must trust.

Each test runs `dageist bridge --port 0` in a home folder of its own. The cache
and the data of an application that a person runs stay untouched. The test sends
the host the commands of the view over loopback HTTP. The connection and every
read and write have the deadline of a command, so a silent bridge fails the
test. The test checks these cases:

- **Documents.** `node_document` works out the steps of the sample transform
  `Order lines` in the worker, and `rows_after_step` reads the rows after its
  last step. One worker process serves all of it.
- **Tables.** `graph` and `node_inputs` give the columns that the worker reads
  from the Parquet and CSV files of the sample.
- **Recovery.** The worker process is killed. The host starts the worker that
  replaces it and serves the same rows from it. `retry_engine` starts no other
  worker while one is healthy.
- **Ending.** The host ends without asking, as a crash does, and the worker ends
  with it.

The recovery and ending tests list the processes of the system, so they run on
Unix and on Windows. The check does not read the large sample table that
`open_sample_working_window` generates. The worker tests of `dageist-polars` read
tables through the worker. The check does not read the compatibility digest from
the welcome of the worker, because the bridge does not serve it. The worker
tests of `dageist-polars` hold it.

## Check The Bridge Behind The Development Server

Behind the development server of Vite, the `Host` check of the bridge cannot
protect the forwarded path. The module comment of
[bridge.rs](../../../../crates/dageist-tauri/src/bridge.rs) gives the reason.
To check the protection by hand, start the bridge and the development server.
Then send this request:

```sh
curl -i -X POST -H 'Content-Type: application/json' -H 'Host: other.example:5173' -d '{}' http://localhost:5173/bridge/core_identity
```

Vite stops the request before the bridge and answers `403`. The same command
without the `Host` option is answered `200`.

## Time The Engine Without The Application

The example `measure` of `dageist-polars` serves blocks of the size that the grid
asks for from a table in a folder that you name. Its doc comment in
[measure.rs](../../../../crates/dageist-polars/examples/measure.rs) gives the
command.
