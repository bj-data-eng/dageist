# How-To

These procedures assume [getting started](getting-started.md) succeeded. Run
commands from the repository root. [AGENTS.md](../AGENTS.md#command-inventory)
owns command selection, concurrency and host-monitoring policy.

## Check The Core

The core has no host or view dependency, so it builds and tests quickly:

```sh
cargo test --offline --locked -p dageist --lib
cargo clippy --offline --locked -p dageist --all-targets --no-deps -- -F unsafe-code -D warnings
```

Expect the tests to pass and Clippy to report no warnings. `-F unsafe-code` rejects any
`unsafe` code in the checked package.

## Check The View

Type-check, lint and format-check the view and its Vite configuration, then
bundle the view into `ui/dist/`:

```sh
npm --prefix ui run check
npm --prefix ui run lint
npm --prefix ui run format:check
npm --prefix ui run build
npm --prefix ui run test
```

All five commands exit successfully. The lint prints nothing when it finds no
problems; it treats warnings as errors and also reports suppression comments
that no longer suppress anything. `format:check` reports files whose formatting
differs from the formatter's output without changing them. `ui/dist/` then
holds `index.html` and an `assets/` folder with the bundled script and
stylesheet. `test` runs Vitest once over the view's data layers: the decoders
in `ui/packages/host`, which read what the host sends and are tested against
the [snapshots written from Rust](#refresh-the-step-report-snapshots) with
expectations written by hand, the bridge host in the same package, against a
stand-in for `fetch`, and the step editor's functions that translate steps
out of the document the host holds, prepare the engine's report for display and
schedule requests, against the same snapshots. React components have no tests. Name a file to run only its tests,
as in `npm --prefix ui run test -- decode-run`.

Add a development dependency with
`npm --prefix ui install --save-dev --save-exact --legacy-peer-deps <package>`.
Without `--legacy-peer-deps`, npm 10 stops with `Cannot read properties of null
(reading 'edgesOut')` while it resolves Vitest's optional peers. The lock file
the flag writes passes `npm ci`.

To restore `ui/node_modules/` from the local npm cache without network access,
run `npm --prefix ui ci --offline`.

## Work On The View In A Browser

The view in a plain browser reaches the real engine through the bridge, a
subcommand of the `dageist` binary that serves the host's commands over local
HTTP. The host embeds `ui/dist/` at compile time, so a fresh checkout cannot
build the binary until the view is built once; [check the view](#check-the-view)
or run:

```sh
npm --prefix ui ci --offline
npm --prefix ui run build
```

Then start the bridge in one terminal, which builds the binary if it is missing,
and Vite's development server in another:

```sh
cargo run --offline --locked -p dageist-tauri -- bridge
npm --prefix ui run dev
```

Open `http://localhost:5173`. The status at the foot of the side panel reads
`dageist 0.1.0` once the page has reached the bridge, and the steps, the
canvas, the node's inputs and the table
show what the application shows. The page updates as files under `ui/` change,
with no build of the application. The bridge prints
`dageist bridge listening on http://127.0.0.1:7878` when it is ready. The
development server forwards the page's requests under `/bridge` to it.

The first request that opens the sample table generates it into the
application's cache folder, as the application does, and a sample the
application generated is reused. The bridge holds the open table for as long as
it runs, so restarting it closes the table the page had open.

When the bridge is not running, the page says so and shows the command above.
Start it and reload the page. To use another port, give both sides the same
one:

```sh
cargo run --offline --locked -p dageist-tauri -- bridge --port 7000
DAGEIST_BRIDGE_PORT=7000 npm --prefix ui run dev
```

The browser opens the steps editor as a second tab where the application opens
a window, and the tabs carry their messages over a broadcast channel. Stop the
bridge and the development server with Ctrl+C. The bridge listens on `127.0.0.1`
only and serves only a page that reaches it through that address or
`localhost`; see [the bridge](explanation.md#the-bridge) for why. It is run from
`cargo run`, a debug build. A release build of the binary has no console on
Windows, because the host sets `windows_subsystem = "windows"` for releases.

## Work On The View In The Application Window

What only the application window has, such as its title bar, the position of its
window controls and the browser keys it turns off, is seen in the window
itself. A debug build can load the view from the development server rather
than from `ui/dist`, so the window updates as files under `ui/` change, as the
browser does. Start the development server, then build and open the window
with a development address set for this build only. `tauri.conf.json` is left
unchanged:

```sh
npm --prefix ui run dev
TAURI_CONFIG='{"build":{"devUrl":"http://localhost:5173"}}' cargo run --offline --locked -p dageist-tauri
```

The window needs no bridge: it reaches the host through Tauri. A change to
the window's own settings in `tauri.conf.json`, or to the permissions in
`capabilities/`, takes effect only once the window is built and opened again.
If the page fails its first load, for example while a file it imports is
missing, the window stays blank, and a later change does not bring it back:
quit the window and open it again.

## Format The View

When `format:check` reports a file, let the formatter rewrite it:

```sh
npm --prefix ui run format
```

The formatter owns all layout in `ui/`, including the JSON, CSS and HTML
files. Do not adjust its output by hand. Run `format:check` again to confirm
that nothing is reported.

## Suppress A Lint Finding

Fix the code when the linter reports a problem. When a finding is a deliberate
exception, suppress that one rule on that one line and state the reason:

```ts
// The menu opens only after the click handler has set `selection`.
// oxlint-disable-next-line typescript/no-non-null-assertion
const node = selection!;
```

Do not disable a rule for a whole file, and do not relax
[ui/.oxlintrc.json](../ui/.oxlintrc.json) to clear a single finding.

## Check The Host

The host embeds `ui/dist/` at compile time, so [check the view](#check-the-view)
first:

```sh
cargo test --offline --locked -p dageist-tauri
cargo clippy --offline --locked -p dageist-tauri --all-targets --no-deps -- -F unsafe-code -D warnings
```

The tests prove the `core_identity` command returns the core's identity and
serializes it in the shape the view expects. They also prove that opening the
sample table generates it only when it is missing and reports its figures as
strings, and that `table_block` answers through Tauri's IPC layer with a
[frame](reference.md#the-block-frame) of row numbers, a report and Arrow bytes,
for a working window and for a stored result, or with a message. They also
prove how a count, a size and a time are written. They prove that asking twice for
the steps window opens it once, and that the capability names its label. They
run against Tauri's mock runtime and do not open a real window.

They also prove the `operation_catalogue` command's view of the catalogue,
and that `ui/packages/host/fixtures/catalogue.json`, the copy of that view the
view's tests decode and the bridge's tests compare its answers with, is current.

The node commands are tested through the same IPC layer, on the transform of
the timing corpus (`crates/dageist-test-support/corpus/timing`):
`node_inputs` gives the table the steps start from and each other input with
its columns or dtype; `node_document` gives the document the
host holds, its revision and the report of each step, whether valid, refused at
the method Polars names, incomplete, or not run behind a refused one, with the
dtype after each method and what the tables of allowed combinations say of each
call; `edit_document` makes each of the engine's edits, answers with the edited
document at its next revision or with the engine's refusal as a `problem` and its
message, and fails as `stale` for a revision that is not the current one;
`rows_after_step` gives the rows after a step of a revision as strings, a null as
`null`, and rejects a limit above 1,000 rows, a step that is not in the document,
a step that was not run and a stale revision. Every expected value is written by
hand from the sample's seven rows. The tests also prove that the snapshots in
`ui/packages/host/fixtures/` are current.

The bridge is tested without a socket and through one on a loopback port. The
tests send requests as bytes to the bridge's handling and read the answers
back, for each served command, with the views compared with the snapshots in
`ui/packages/host/fixtures/`. They prove that a request from a `Host` that is
not the bridge's own loopback address and port, one whose body is not sent as
`application/json`, an unknown command, a method other than `POST` and a body
that is not the command's arguments are each refused before a command runs;
that no answer carries a cross-origin header; that the open table is kept
between connections; that the bridge listens on `127.0.0.1` and no other
address; and that the cache folder it uses is the one Tauri names. The command
line's reading of `bridge` and `--port` is tested beside it. The tests do not
start Tauri, and they serve a small sample from a temporary folder.

### Check The Host Through A Real Worker

The tests above give the host the in-process adapter, so none of them goes through the engine client or a
worker process. One check does, as the application runs: it serves the sample workspace through the engine
worker the host starts for itself. Build the view first, then run the host's `real_worker` test with the
`embedded-polars` feature:

```sh
pisct run --timeout-seconds 3600 -- cargo test --offline --locked \
  -p dageist-tauri --features embedded-polars --test real_worker
```

The test needs no worker to be built beforehand and no variable, and that is why it finds its worker the way it
does. With the feature the host is its own worker: it starts itself as `dageist engine polars` and talks to
that child over pipes, as a release does. Cargo builds the host for an integration test and gives the test
its path as `CARGO_BIN_EXE_dageist`, so the worker is whatever that build holds, with the features the test
asked for, and cannot be a stale build or another one. The other ways to find a worker, `DAGEIST_POLARS_ENGINE`
or the `measure` worker beside the host, are a separate build and a variable a test has to trust.
Each test runs `dageist bridge --port 0` in a home folder of its own, so it never touches the cache or the
data of an application a person runs, and sends the host the commands the view sends over loopback HTTP, as
the bridge's own tests do, with no code of the host in the test. The connection and every read and write have the
deadline of a command, so a bridge that does not answer fails the test instead of holding it. The first run builds Polars into the host, and
a run after it takes a few seconds.

- **Documents.** `node_document` works out the steps of the sample's `Order lines` transform in the worker,
  and `rows_after_step` reads the rows after its last step. The expected counts and totals are worked out by
  hand from the sample's rows, and the test holds that one worker process served all of it.
- **Tables.** `graph` and `node_inputs` give the columns the worker reads from the sample's Parquet and CSV
  files, and the table and the value a transform's steps start from and take.
- **Recovery.** One test kills the worker process and reads the same rows again: the host starts the worker
  that replaces it, which is another process, serves the same nine lines from it, and `retry_engine` answers
  without starting another worker, on the healthy worker before it is killed and on its replacement after. The
  check does not read the digest of the engine's compatibility from the worker's welcome, since the bridge does
  not serve it; the worker's own tests hold it. Another ends the host without asking, as a crash does, and holds that the worker
  ends with it. Both list the processes of the system, so they run on Unix only; the other tests run wherever
  the host does.

The large sample table that `open_sample_window` generates is not read here: it is two million rows of
Parquet, so reading it through a worker is left to the worker's own tests, below.

### Refresh The Catalogue Snapshot

After a change to the catalogue, its language file or the view of it, the
snapshot test fails and says how to refresh
`ui/packages/host/fixtures/catalogue.json`. Write it from the host's own
serializer, then format it as the view's formatter expects:

```sh
DAGEIST_REFRESH_CATALOGUE=1 cargo test --offline --locked -p dageist-tauri catalogue::tests::the_snapshot_is_what_the_command_returns
npm --prefix ui run format
```

The test compares the file with the view by value, so the formatter's
layout does not affect it. Never edit the file by hand.

### Refresh The Table Snapshots

After a change to the views of an opened table or to the frame of a block, the
snapshot test fails and says how to refresh the four `table-*.json` files in
`ui/packages/host/fixtures/`. They are the shape of an opened working window and
of a stored result, at a fixed open time, and a block of each as its frame in
hexadecimal, at a fixed build time:

```sh
DAGEIST_REFRESH_TABLE_SNAPSHOTS=1 cargo test --offline --locked -p dageist-tauri sample_table::tests::the_snapshots_are_what_the_commands_return
npm --prefix ui run format
```

Never edit the files by hand.

### Refresh The Step Report Snapshots

After a change to the timing corpus, the step document or its running, the walk
of the tables, the catalogue's laziness, or the views of what they report, the
snapshot test fails and names the file that differs. Eight files in
`ui/packages/host/fixtures/` are written by one test: `node-inputs.json` from
`node_inputs`, `node-document.json` from `node_document`, the corpus's own
steps as the host holds them with the report of running them,
`step-report.json` from running the corpus's steps,
`step-report-refused.json` from a document whose second step the tables refuse, with
the words they recorded of Polars, and whose third is not run, `step-report-incomplete.json` from one whose second step
holds something still to be picked, which the third waits for,
`step-rows.json` from the rows after the `days_open` step,
`step-report-variants.json`, a report the host builds by hand to hold the
variants no real document gives together, and `vocabulary.json`, the words of
every closed list in a report, an edit and the catalogue, written from the
engine's own lists of variants. The view's tests compare the decoders' word
lists with `vocabulary.json`, so a variant the engine adds makes them fail until
the contract and the decoders name it. Write the files from the host's own
serializer, then format them, then run the view's tests, which decode them:

```sh
DAGEIST_REFRESH_STEP_REPORTS=1 cargo test --offline --locked -p dageist-tauri node::tests::the_snapshots_are_what_the_commands_return
npm --prefix ui run format
npm --prefix ui run test
```

The test compares the files with the views by value. Review the diff: a change
that the decoders refuse is a change of shape the view has to follow, in the
contract and in `ui/packages/host/src/`. Never edit the files by hand.

### Refresh The Graph Snapshot

`ui/packages/host/fixtures/graph.json` is the graph view of the host's timing
corpus, as the `graph` command reports it. Each file's folder is
written as `/sample`, so the snapshot does not hold the folder of the machine
it was written on. After a change to the corpus, to working a graph out
or to the graph view, the host's snapshot test fails. Write the file again,
format it, and run the view's tests, whose decoder and canvas tests read it:

```sh
DAGEIST_REFRESH_GRAPH=1 cargo test --offline --locked -p dageist-tauri graph::tests::the_snapshot_is_what_the_command_returns
npm --prefix ui run format
npm --prefix ui run test
```

### Refresh The Edit Snapshots

After a change to the engine's edits, their requests or the views of the
document and of an answer to an edit,
`document::tests::the_snapshots_are_what_the_commands_return` fails and names
the file that differs. Two files in `ui/packages/host/fixtures/` are written by
it from `edit_document`: `edit-edited.json`, the answer to an edit that was
made, and `edit-refused.json`, the answer to a list of two edits whose second
the engine refuses. Write them from the host's own serializer, format them, then run the view's tests:

```sh
DAGEIST_REFRESH_EDITS=1 cargo test --offline --locked -p dageist-tauri document::tests::the_snapshots_are_what_the_commands_return
npm --prefix ui run format
npm --prefix ui run test
```

Review the diff and never edit the files by hand.

### Refresh The Offers Snapshots

After a change to the tables of allowed combinations, the rules, the offers or
the views of them, `offers::tests::the_snapshots_are_what_the_commands_return`
fails and names the file that differs. Nineteen files in
`ui/packages/host/fixtures/` are written by it: `offers-root.json`,
`offers-value.json` and `offers-condition.json` from `offers_at`,
`fits-root.json` and `fits-argument.json` from `candidate_fits`,
`literal-expression.json`, `literal-root-and-argument.json`, `literal-integer.json`,
`literal-date.json`, `literal-unread.json`, `literal-boolean.json`, `literal-list.json`,
`literal-list-unread.json` and `literal-sample-values.json` from `read_literal`,
`options.json` from `option_offers`, `step-entries.json` from
`step_entries`, `wraps-value.json` and `wraps-root.json` from `wraps_at`, the
functions that can take the expression so far in a parameter, where it has a value and where
it has none yet, and `offers-grid.json`, every call in every context, after every state
of the expression so far,
which the view's grid test runs through the editor's functions to find what the
editor cannot express:

```sh
DAGEIST_REFRESH_OFFERS=1 cargo test --offline --locked -p dageist-tauri offers::tests::the_snapshots_are_what_the_commands_return
npm --prefix ui run format
npm --prefix ui run test
```

Review the diff. When `offers-grid.json` changes, the view's grid test, in
`ui/packages/steps/src/model/grid.test.ts`, may fail: the declared gaps in
`ui/packages/steps/src/model/limits.ts` are to be updated with the change, or
the editor is to draw what the engine allows. Never edit the files by hand.

### Refresh The Census Snapshot

After a change to a variant the step editor has to handle, such as a variant of an expression's first call (`start`), a kind of
parameter, a class of dtype, a cause or rule of a refusal, a state of a step or of its rows or a
kind of input, `report::census::tests::the_snapshot_is_what_the_host_reports` fails and names
`ui/packages/host/fixtures/census.json`. The census lists every such variant from the Rust types:
a type with a list of all its variants is read through it, and any other is listed by
`every_variant!` in `crates/dageist-tauri/src/report/census.rs`, which takes one arm for each
variant by name and expands a `match` with no wildcard arm, so adding a variant fails to compile
until it has an arm. Write the file from there, format it, then run the view's tests, which decode
it:

```sh
DAGEIST_REFRESH_CENSUS=1 cargo test --offline --locked -p dageist-tauri report::census::tests::the_snapshot_is_what_the_host_reports
npm --prefix ui run format
npm --prefix ui run test
```

Review the diff. A variant the census gains that the editor does not draw fails the view's census
test, in `ui/packages/steps/src/model/census.test.ts`, until the editor draws it or
`ui/packages/steps/src/model/limits.ts` declares it as a gap with its reason. Never edit the file by
hand.

### Refresh The Memory Snapshot

After a change to what the host writes of the memory of the machine and of the engine worker, to
how a size is written or to the host's `engine_memory` command,
`memory::tests::the_snapshot_is_what_the_host_reports` fails and names
`ui/packages/host/fixtures/memory.json`. It holds the views of readings the test builds by hand, so
it does not depend on the machine it is written on. Write the file, format it, then run the view's
tests, which decode it:

```sh
DAGEIST_REFRESH_MEMORY=1 cargo test --offline --locked -p dageist-tauri memory::tests::the_snapshot_is_what_the_host_reports
npm --prefix ui run format
npm --prefix ui run test
```

Review the diff. Never edit the file by hand.

### Refresh The Corpus Snapshot

After a change to the catalogue, to the tables of allowed combinations, to what the engine's edits
put in a part of a document they add, to the walk or to a report, `corpus::tests::the_snapshot_is_what_the_host_reports`
fails and names the file of `ui/packages/host/fixtures/corpus-*.json` that differs. The corpus is
step documents the engine made by its own edits and the report the host gives of each, written by
`crates/dageist-tauri/src/corpus/`: an expression of methods that stands after each shape of value the
engine allows each method after, each function an expression can begin with, each variant of an
expression's first call (`start`), each step of the catalogue with each parameter it has, a refusal
for each cause and for each rule and stage the tables give a call, and an expression in each of the
45 contexts. The other tests of the module hold what
it holds against the engine's own tables, so a catalogue entry, a step, a parameter, a context or a
variant of `start` that no document holds fails there, naming it. Write the files, then run the view's
tests, which rebuild every document:

```sh
DAGEIST_REFRESH_CORPUS=1 cargo test --offline --locked -p dageist-tauri corpus::tests::the_snapshot_is_what_the_host_reports
npm --prefix ui run test
```

The files are written one document to a line, which `npm --prefix ui run format` leaves alone: they
are in the formatter's ignore list in `ui/.oxfmtrc.json`, for indented they would be four times as
long. The run builds the engine's tables of every context once, one context to a thread, which takes
about half a minute. Review the diff. A document the corpus gains that holds a part the editor
cannot build fails the view's corpus test, in `ui/packages/steps/src/model/corpus.test.ts`, until the
editor draws it or `ui/packages/steps/src/model/limits.ts` declares it as a gap with its reason. Never
edit the files by hand.

## Open The Sample Table

The `Table` workspace shows a generated documents table of about two million rows
and 300 columns. Build the view and launch the release application with its
embedded worker.

```sh
npm --prefix ui run build
cargo run --release --offline --locked -p dageist-tauri --features embedded-polars
```

For development and worker diagnostics, use the separate worker described in
[the build instructions](#build-the-application-and-its-engine-worker).

The first time the workspace opens, the host writes the sample, about 2 GB of
Parquet, into a `documents-…` folder in the application cache
(`~/Library/Caches/io.github.bj-data-eng.dageist/` on macOS). Later runs reuse
it. Delete the folder to reclaim the space; it is generated again when needed.

The workspace has two modes. `Working window` loads every row of the first 500 keys
into memory. `Whole result` leaves the table in its Parquet files and reads
each block from disk as you scroll.

To time the engine without the application, run
`cargo run --release --offline --locked -p dageist-polars --example measure`.
It serves blocks of the size the grid asks for, 140 rows by 17 columns, from a
table in the folder you name, and generates one there only when it has none.

## Check The Fuzz Framework

`dageist-fuzz` is a workspace member outside `default-members`, so name it. It
does not need the view or the host:

```sh
cargo test --offline --locked -p dageist-fuzz
cargo test --offline --locked -p dageist-fuzz --all-features
cargo clippy --offline --locked -p dageist-fuzz --all-targets --all-features --no-deps -- -F unsafe-code -D warnings
```

Expect the tests to pass and Clippy to report no warnings. The campaign tests that build
isolated source checkouts and run sanitizer-guided targets are ignored by
default; the [crate README](../crates/dageist-fuzz/README.md) describes how to
run them, and the crate's controlled author fixture under
`crates/dageist-fuzz/tests/fixtures/subject/` is a standalone workspace with its
own lock file.

## Check Formatting

```sh
cargo fmt --all -- --check
```

The command prints nothing and exits successfully when all Rust sources are
formatted.

## Check The Public API Audits

The files under `api/` record the public API of the core, of each library
crate under `crates/` and of the Polars crates the steps are built from, one
line per public item. The generator in `api/generator/` writes them from
rustdoc JSON, with the nightly toolchain the whole workspace uses.

To see what is audited, and to check every audit against the current source:

```sh
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --list
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --check
```

The check prints `current` and the path of each audit and exits successfully.
A stale or missing audit makes it fail with `stale API artifacts:` and the
audits' names; it never writes. `--root`, `--polars` or `--crate <name>`
limits either command to the core, the Polars audits or one audit.

A Polars audit starts with the crate's version and, one per line, the features
a build of `dageist-tauri` enables for it. Those are the features a release
is built with, which can be more than
[crates/dageist-polars/Cargo.toml](../crates/dageist-polars/Cargo.toml) names,
because Polars' own crates turn features on for each other. The generator
refuses to write a Polars audit when documenting the crate on its own would
resolve other features than that build.

`api/polars/python.txt` traces the Python API of the same release. For each
public method, property and operator of `Expr` and its namespaces,
`when`/`then`, `LazyFrame` and `LazyGroupBy`, and each function of
`polars.functions` and `scan_*` function, one line gives:

- its parameters with their defaults;
- the binding methods it calls;
- the public Rust items those reach;
- how it is built: the same name in Rust, another name or several Rust items,
  in Python from other calls, or not resolved to a public Rust item;
- the other Polars calls it is built from, when it has any.

A binding call made through code the item delegates to is counted as the
item's own: private helpers in any module; the engine or resolver object a
helper returns or that the item makes; and class methods such as
`pl.LazyFrame.from_lazyframe_resolver`. Take a parameter that defaults to `False`
or `None` and that the function never assigns. Where the call does not pass it,
an `if` that tests it as `flag`, `not flag`, `flag is None` or
`flag is not None` keeps only the branch the default takes. For example,
`if background:` drops its body. Tests that combine the parameter with anything else
keep both branches. A call that spreads `*args` or `**kwargs` keeps every
branch. The item's own public methods are not followed; they are listed as what
it is built from.

The header counts each kind and says what is not covered, such as the eager
`DataFrame` and `Series`. The generator reads the Python with Python's own
parser, through `python3` and
[api/generator/python/inventory.py](../api/generator/python/inventory.py), so
no Python package needs installing. The parser must read the syntax Polars is
written in, so `python3` must be at least the oldest Python that Python
Polars supports, 3.11 at this release. It reads the binding in
`vendor/polars/crates/polars-python` with a Rust parser, and the Rust API from
the other Polars audits as they are on disk. `--polars` refreshes those first;
`--crate python` reads them as they are.

Cargo's offline mode needs every crate in [Cargo.lock](../Cargo.lock) in the
local cache, including crates for other platforms. If the check reports a
crate it cannot download, fetch the locked crates once with
`cargo fetch --locked`.

### Check That The Application Side Has No Polars

Polars is the engine's: the adapter and the harness that holds it to Polars
build and run it, and the host embeds the adapter. Every other package of the
workspace is the application side, so a package added to the workspace is on it
until the check says otherwise. None of them may have a package built from
`vendor/polars`, or a Polars crate from any other source, in its dependency
tree:

```sh
python3 api/check-application-side.py
```

The check reads `cargo metadata` with every feature on, offline and locked, and
follows each application-side package's normal, build and development
dependencies. Only the core's one development dependency, on the adapter, is
left out, because its integration tests inject the adapter. A failure prints, for each package that
reaches Polars, the first path to it, such as
`dageist-editor -> dageist-polars -> polars`, and exits with status 1.

A test that needs Polars is a test of the harness, `dageist-polars-fuzz`, or of
the adapter. A test of an application-side package uses the fakes and builders
of `dageist-test-support`, which has no Polars either.

The native access that only tests use is behind the adapter's `test-util`
feature, which is off by default and absent from the audited API. It is on in
test builds, since the adapter's own tests, the harness, the core's tests and
the host's tests turn it on in their dependency: Cargo builds the adapter once
with it for those tests, including the `dageist-tauri` test binary and the
engine binary built during `cargo test -p dageist-polars`. It holds one check too: the builders
of `sample` and `list.sample` refuse a sample with replacement of more than a thousand values or a
fraction above 3, a last backstop for the tests that builds nothing past it. It is never on in a
product build, such as `cargo build -p dageist-tauri --features embedded-polars`, which refuses no
size.

### Check Native Allocator Selection

Build the view so the host can embed it, then run the allocator check from
the repository root.

```sh
npm --prefix ui run build
python3 api/check-polars-allocators.py
```

The check reads `cargo metadata` for the packages that are the adapter or depend on it, as a
normal, optional or development dependency. It runs the allocation accounting test by itself in
each target that declares the allocator, and fails on a binary, test or example of those packages
that neither declares it nor is named, with its reason, in the script's `EXEMPT` list. The
standalone worker and the adapter's measurement example declare the allocator unconditionally.
The host declares it under `cfg(any(test, feature = "embedded-polars"))`.
The default host build uses its ordinary allocator. The adapter's startup tests
cover allocation and actual spilling separately.

### Refresh The Audits After A Change

After a change to the public API of the core or a crate, or after a Polars
upgrade or a change to the Polars features, refresh the affected audits from
the changed source:

```sh
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --crate dageist-editor
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --polars
```

Without a selector the command refreshes every audit; `--polars` refreshes the
Python audit after the Polars audits it reads. Read the diff and
explain each change from its source change; a Polars upgrade shows every
added, removed and changed item, and every feature that is turned on or off.
Keep the source change and the refreshed audits in one review.

### Check The API Tool

The generator's tests use its own workspace. The workspace's toolchain applies
to it too:

```sh
cargo test --offline --locked --manifest-path api/generator/Cargo.toml
cargo clippy --offline --locked --manifest-path api/generator/Cargo.toml --all-targets -- -F unsafe-code -D warnings
cargo fmt --manifest-path api/generator/Cargo.toml -- --check
```

The ignored tests run pinned Cargo and rustdoc. The small workspaces test
the dependency audit, a release feature mismatch and the omission of a
required host feature. The Dageist release comparison is also tested against
the host with `embedded-polars` omitted. Run these tests when the generator's
Cargo or rustdoc handling changes:

```sh
env -u CARGO_TARGET_DIR CARGO_NET_OFFLINE=true cargo test --offline --locked --manifest-path api/generator/Cargo.toml --lib -- --ignored
```

## Add Entries To The Catalogue

A new entry is data in `crates/dageist-catalog/src/entries.rs` and its words in
`en.toml`, with each parameter as the signature in `api/polars/python.txt` has it. Refresh
[the tables](#refresh-the-tables-of-allowed-combinations) and the
[snapshots the host writes](#refresh-the-offers-snapshots), then run the engine's tests, which check
the entry against Polars: its dtypes, its parameters and defaults, its words, and the facts the walk
reads. A method with an expression parameter is checked by
`allowed::tests::broadcast`: for each such parameter it gives Polars a receiver of one value and a
column for the operand, and holds the catalogue's `broadcasts` to whether the result is many values,
so a parameter that Polars does not meet a receiver of one value with each value of, as one that takes
one value only, has to say so with `not_broadcasting`. A test that cannot measure a parameter is
listed there with the reason. A parameter of the [pattern kind](explanation.md#the-pattern-kind) is
given the harness's pattern, one with a named group that every method of the `str` namespace accepts, wherever the
generator of the tables builds the call; a pattern that names the fields of what the method gives, as
`str.extract_groups` does, has its result named by the pattern at the walk and not by the table. A
parameter of the time zone kind is given the zone `UTC` and a required choice its first word, and `dt.strftime` the
format `iso`, which every dtype takes, wherever the generator builds the call; what the zone a call is given
decides of what it gives, a time-zone-aware `Datetime` in it or a naive one, is the walk's, as is whether a duration string
given to a method that reads one is a duration Polars reads, which it asks of Polars with the dtype that the method follows.
A method that takes some of the values it follows, so that the data or the arguments decide how many it
gives, is named in `Counting::of` in `crates/dageist-catalog/src/counting.rs` with what decides it, and the
walk works its count out of the arguments in `counted_by` in `crates/dageist-editor/src/document/walk/counts.rs`. A function whose
result's length its arguments decide, as the ranges and `repeat` do, is named there too, as
`Counting::TheArguments`, and the walk asks `made_by` in `crates/dageist-editor/src/document/ranges.rs` how many values it
gives and what no arguments make of it; its expression parameters that Polars takes as one value say so with
`reading_one_value`, and the generator of the tables lists them in `SCALAR_ONLY`. The
generator of the tables then writes `counted` for it in the dtype and option tables, whatever three rows give, and
measures its context going on to one value. The fuzz target draws such a method, and such a function, only where
`DAGEIST_FUZZ_FOCUS` names it: a campaign without a focus that draws them finds counts that no control settles, as
[the explanation](explanation.md#what-the-tables-are-checked-against) lists.
A method that reads, names or makes a struct, which is a method of the `struct` namespace, `value_counts`, `rle`,
`to_physical`, `str.split_exact`, `str.splitn`, `list.to_struct`, `arr.to_struct` or `polars.struct`, is listed in
`makes_or_reads_structs` of `allowed_fuzz/generate.rs`. The fuzz target draws it only where `DAGEIST_FUZZ_FOCUS`
names it, and then draws struct columns of fields of its own, which the first line of a case names under `a_struct`
and `b_struct`, so that Polars is given the same schema the walk reads. A new call of that kind is given its names,
numeric arguments and options in `struct_arguments` of the same file, with the names that are fields and names that are not,
and it is focused on as `struct.,value_counts,rle,to_physical,str.split_exact,str.splitn,list.to_struct,arr.to_struct,struct` is.
A method that follows a list or an array is measured on the classes `measured_classes` in
`crates/dageist-catalog/src/allowed/table.rs` names: the 26 of `Representative::MEASURED`, to which `Representative::sibling` maps a list or an
array of another element dtype; those and the lists and arrays of
the core element dtypes, for a method `SENSITIVE` names, whose answer depends on the element dtype; and every
class, for a method of the `list` or the `arr` namespace and for `Expr.explode`, the native explode that
`Expr.list.explode` is, which gives the elements of a list or an array whatever their dtype. The test
`allowed::tests::siblings` runs Polars on every combination that is mapped to another and fails with the
methods that need to be named, or that are named and need not be, so a new method is held to the claim by
running it. A method that Polars panics on for an element dtype says so in `Rule::forbids_receiver`, which
the tables, the offers and a run of a document read before they ask Polars, and `allowed::tests::panics`
runs the combination in a process of its own to show it.
A method that Python takes one of two parameters of, as `fill_null` takes a `value` or a `strategy` and `reinterpret`
a `signed` or a `dtype`, marks the one a step always gives with `with_at_least_one`, which a Boolean parameter may carry as an
expression parameter does, and the other `given_in_place_of` it. A named rule refuses neither and both, as Python does, at the
call and at the second; the generator of the tables gives the method the one it always gives where `companions` names
it, writes each option in place of another as a line of its own, and the campaign draws one of the two.
A call that may give neither, as `sample` may give neither `n` nor a `fraction` and takes one value, marks the one it
takes in place of the other with `given_in_place_of` alone: an expression stands in place of an expression, the
generator gives it no line of its own, `axes::arguments` does not give the two together, and a named rule refuses both
at the second.
A new step of a table also needs what a new step starts with, in `step_entry` in
`crates/dageist-editor/src/catalog/starting.rs`, and, where it has a Boolean or a choice parameter, what the generator
of the option table gives it to run on, in `option_step` under `crates/dageist-polars/fuzz/tests/tables/`.
A step that holds no expression is drawn for itself by the fuzz target, where it is listed among the
`Plain` steps of `allowed_fuzz/generate.rs` with the arguments Polars takes of it.
A call of a group by, which follows `group_by` in [a step that groups](explanation.md#the-step-that-groups),
is built by `Build::GroupedStep`, which continues the group by, or `Build::GroupedEnd`, which finishes it in a
table, and is in the family `Grouped`. What it starts with when the editor adds it is `start_method` in
`crates/dageist-editor/src/catalog/starting.rs`. A shortcut that aggregates every column that is not a key is
asked of the tables for the method it stands for in `shortcut_columns` of
`crates/dageist-editor/src/document/walk/steps.rs`, and `crates/dageist-polars/fuzz/tests/grids/group.rs` holds it to Polars.
Last, run the fuzz target for more seeds than the engine's tests do,
[as below](#check-the-tables-against-polars).

## Omit A Deprecated Form

A form of a parameter that Polars deprecates is [omitted](explanation.md#the-omitted-forms), not catalogued, and
only where the form that replaces it is catalogued. Name a rule in `Rule` in
`crates/dageist-catalog/src/allowed/rules.rs` whose words say what to give instead, and make the offers refuse the
form with it, as `Rule::forbids_argument` does for `is_in`: the offers, the tables' generator and a run of a document
read it before they ask Polars. List the form in `crates/dageist-catalog/src/omitted.rs`, with the entry and the
parameter, the Polars issue and warning, the bug that prompted the omission where there is one, and the rule, and
teach `step_holding` in `crates/dageist-editor/tests/document/omitted.rs` to build a step that holds it: the test
there holds each listed form to the walk. Then refresh [the tables](#refresh-the-tables-of-allowed-combinations), the
[snapshots the host writes](#refresh-the-offers-snapshots) and the public API audit of the engine, and name the rule
in the view's `RULE_NAMES` in `ui/packages/host/src/contract.ts`.

## Refresh The Tables Of Allowed Combinations

The files `counts.txt`, `dtypes.txt`, `contexts.txt` and `options.txt` in
[api/catalogue/](../api/catalogue/dtypes.txt) hold what Polars does with every
combination of the catalogue, as
[the explanation](explanation.md#which-combinations-polars-allows) describes.
The `tables` target makes them again. A comparison failure names the changed
file and some of the differing lines. The generator lives under
`crates/dageist-polars/fuzz/tests/tables/`.

```sh
cargo test --offline --locked -p dageist-polars-fuzz --test tables
```

The tables are measured in the profile `measure`, which builds Polars as its release does,
optimised and without debug assertions or overflow checks, so they are what Polars does in the
application ([the explanation](explanation.md#how-dageist-is-built) says why). A debug build
measures the same tables today and checks them with the engine's tests, and refuses to write them.
To write them again, which takes a few seconds to twenty, run the test with the variable set in
that profile, then build and test again so that the engine embeds the new files:

```sh
DAGEIST_REFRESH_TABLES=1 cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test tables allowed::tests::artifacts
cargo test --offline --locked -p dageist-polars-fuzz --test tables
```

A table that a debug build measures otherwise than `measure` fails the engine's tests there: that
is a difference only a debug build of Polars makes, a candidate to report to Polars and not a fact
for the tables.

Never edit the files by hand. Read the diff and explain each changed line from
its source: a line that was allowed and is refused, or was refused at the
schema and now only at the rows, is a change of what the editor may offer; a
changed reason with the same outcome is Polars rewording. Each context has a
line for the expression that continues and one for the expression that ends, and a
refresh shows them apart: a line that continues and is now allowed is an entry
that may stand where it was refused, and one that ends and is refused is an
entry that may not end an expression there. The header of each file names the tag
of the Python Polars release that `vendor/polars` is at, as `git describe`
gives it there, and its commit, and the counts of allowed and refused
combinations by stage. A refresh is reviewed with the change that caused it.

A named rule is in `crates/dageist-catalog/src/allowed/rules.rs`. Adding one
changes the `rules` column of the context table, so refresh the tables with it.
A rule of how an expression ends, which is about a dtype, also says in
`Rule::forbids_end` what it makes of a result whose dtype is not known: it does
not refuse it, and `offer` then reports that whether the expression may end is not
known. A rule about a whole expression, or about the keys of a whole join, such as
`key-is-elementwise` and `join-key-names-are-not-repeated`, is asked by
the walk in `crates/dageist-editor/src/document/walk.rs`, which finds what the
expression holds.

## Check The Tables Against Polars

The tables are measured one combination at a time. A property target in
`crates/dageist-polars/fuzz/tests/allowed_fuzz/` makes the combinations they were not
measured as and checks them against Polars, as
[the explanation](explanation.md#what-the-tables-are-checked-against) says. It runs
with the engine's tests, from a fixed seed, on 1000 cases, with the replay of every kept case,
which takes seconds. Campaigns run in the profile `measure`, as Polars' release runs, and the
fixed seed and the kept cases are run there too, in the build the tables are measured in:

```sh
cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz
```

The engine's ordinary tests run the same target in a debug build, a stricter pass: a debug build
of Polars checks overflows and its own assertions, which a release build does not. A finding only
that build makes is a candidate to report to Polars, not a fact for the tables; the limit
`an-overflow` excuses the overflows it panics on, and its kept case replays as one the tables and
Polars agree on in `measure`. A case runs on the stack the application gives the engine there, two
megabytes, so an expression that overflows it ends the process, and the case is `current.case` among the
kept evidence; the bound is approximate, since the application is optimised further and its frames
differ. A debug build, whose frames are far larger, runs a case on 256 megabytes.

It is built on [dageist-fuzz](../crates/dageist-fuzz/README.md)'s `property`
feature, which is a dev-dependency of the engine. A case is the dtypes of the
columns `a` and `b` and a step document, written by the document's own writer
under one line that names the dtypes, and the fields of a column that is a struct and names them, as
`"a_struct":[["k","Int64"],["n",[["p","Date"]]]]`, so a case is plain text:

```text
{"a":"UInt32","b":"String","revision":5}
{"version":1,"steps":[{"id":"s","call":{ … }}]}
```

To run more, name the seed and the number of cases. A campaign runs every case its
seed makes, whatever the cases before it did. It reduces each one that disagrees to the
smallest case that disagrees in the same way, writes that to `target/tmp/allowed-fuzz/`
(or the directory `DAGEIST_FUZZ_KEEP` names) as `<seed>-<its number in the campaign>-<its
length>.case`, and prints them all at the end with how many cases ended each way. Run it
alone, since a case that runs Polars is heavy:

```sh
DAGEIST_FUZZ_SEED=7 DAGEIST_FUZZ_CASES=20000 cargo test --offline --locked --profile measure \
  -p dageist-polars-fuzz --test allowed_fuzz a_campaign -- --ignored --nocapture --test-threads=1 --exact
```

A campaign draws its methods evenly, so the more methods the catalogue holds, the
fewer cases of a seed hold any one of them, and the fewer still hold two together. To
check the methods a change is about as deeply as before, focus the campaign on them.
Name them in `DAGEIST_FUZZ_FOCUS`, separated by commas: a method by its name,
`dt.replace`, or by its identifier in the catalogue, `Expr.dt.replace`, every method
of a namespace by a name that ends in a dot, `dt.`, and a function that
takes expressions, such as the ones that make a `Date` or a `Datetime`, by its name, `date`, or its
identifier, `polars.date`. A function that takes none, `col` and `lit`, is no focus. A step of a table that
the target draws for itself, as it holds no expression (`reverse`, `head`, `limit`, `tail`, `slice`, `first`,
`last`, `gather_every`, `drop`, `drop_nulls`, `drop_nans`, `fill_nan`, `with_row_index`, `max`, `min`, `mean`,
`median`, `sum`, `std`, `var`, `quantile`, `null_count` and `count`), is named by
its identifier, `LazyFrame.head`, and `LazyFrame.` names all of them, for a name such as `reverse` is that
of the method of an expression. The pivot, whose aggregate is evaluated against the values of a group and so
has `element` as its first call most of the time, is named by `LazyFrame.pivot` alone. A step that groups, whose keys, aggregates
and `having` predicates are expressions and whose shortcuts are steps of their own, is named by `LazyFrame.group_by` alone:
the target draws it only where it is named, for a campaign without a focus finds the disagreements that the
[grids of the grouping](explanation.md#grids-settle-what-a-campaign-does-not-reach) and the limits do not settle. A
campaign focused on steps draws one of them for six cases of ten.

Every case of a focused campaign then holds at least one of them. Where an expression draws
another method, or draws its first call, it draws one of them instead one time in four, and the
rest of the case is drawn as without a focus. A case that still holds none is drawn again, and the tally
counts how many were, and so is a case written in more than the 65536 bytes the target admits. Unset or empty, the variable names no focus, and a seed makes the
same cases as without it. A name that is no method, function or step the variable may name is
refused, and the refusal names it. A campaign focused on the methods of `dt` and on `replace_strict`:

```sh
DAGEIST_FUZZ_FOCUS=dt.,replace_strict DAGEIST_FUZZ_SEED=7 DAGEIST_FUZZ_CASES=8000 \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz \
  a_campaign -- --ignored --nocapture --test-threads=1 --exact
```

A batch of new methods lands when focused campaigns on them agree: fresh seeds
focused on the batch's methods of an expression and its functions that take expressions, each run at the default number of
threads and again with `POLARS_MAX_THREADS=2 RAYON_NUM_THREADS=2`, for Polars meets
some parts differently on fewer threads. A broad campaign, with no focus, runs
apart from the focused ones, once for each batch or on a schedule. A disagreement it
finds outside the batch is filed as an issue and does not hold the batch back.

Each case is timed. A case that has not ended in `DAGEIST_FUZZ_DEADLINE_MS`
milliseconds, 15000 unless set, ends the campaign: it exits at once with status 75,
which `cargo test` passes on, after it has kept the case as
`<seed>-<number>-timeout.case`, kept the last case in which any thread panicked, which is
the likely cause when a panic of Polars' streaming executor has left it unable to finish
a query (#102), as `<seed>-<number>-panicked.case`, and printed the findings so far, the
number of the case that did not end and the settings to go on from the next one. The
same settings are in `timeout.env` in the kept directory:

```text
the case 4012 did not end in 15000 ms
the case 4012 is kept as target/tmp/allowed-fuzz/00000000002c402a-4012-timeout.case
likely cause: a thread panicked in the case 4009, an earlier case, kept as …-4009-panicked.case
findings so far: 0
to go on from the next case, run again with
DAGEIST_FUZZ_START=4013 DAGEIST_FUZZ_COUNTED=3980
```

Read the two kept cases, replay them if you like, and run again from the next case.
A case's number counts every case the seed makes that is run, including ones that checked
nothing; the cases a focused campaign draws again for holding no method in focus are not
cases and have no number. `DAGEIST_FUZZ_COUNTED` counts only the cases that checked something,
so it is below the number of the case that did not end: in the example 32 of the 4011 cases
before it checked nothing. A case that did not end counts as one that was checked. `DAGEIST_FUZZ_START` makes the cases before it and
passes them over without running them, so the cases from it on are those of a run that began
at the first, and `DAGEIST_FUZZ_COUNTED` makes the run end where that run would have;
without it every case before the start counts, so the run ends earlier than the one it goes
on from by the cases before the start that checked nothing, and a start beyond the last of
the campaign's cases, which would make none, is refused. `--exact` keeps the other tests whose
names contain `a_campaign` out of the run. A
setting that is not an integer (the seed and the number of cases too), a number of cases of
0, a deadline of 0, a count above the cases before the start or above the number of cases,
and a start that makes more cases than a campaign counts are refused, with the variable
named. A timed campaign removes a `timeout.env` that an earlier run left in the kept directory
when it starts, so one that is there after a timed run is that run's. A campaign that draws more
than a million cases again, as one focused on very few methods does, ends as insufficient coverage, which it says, and still tells
what it found. A relative `DAGEIST_FUZZ_KEEP` is
from the root of the repository, which is where these commands are run, and not from the
package's directory, `crates/dageist-polars/fuzz`, that the tests run in.

A timeout that happens while a case that disagrees is being reduced is kept as
`<seed>-<number>-reduction-timeout.case`, with the case that disagreed kept as it was,
as `<seed>-<number>-unreduced.case`, and told of in the findings so far.

This loop goes on until a campaign ends by itself. It runs in a subshell, so the settings
do not stay in yours, and it follows `DAGEIST_FUZZ_KEEP` if that is set. It stops at any end
that leaves no `timeout.env`, which is a campaign that ran to its last case or one that failed
for another reason, such as a case that disagrees, and leaves every timeout in the kept
directory. A case that ends the process otherwise, as one that overflows the stack does, leaves
no `timeout.env` and stops the loop, and is `current.case` in the directory:

```sh
(
  keep=${DAGEIST_FUZZ_KEEP:-target/tmp/allowed-fuzz}
  case $keep in /*) ;; *) keep=$PWD/$keep ;; esac
  export DAGEIST_FUZZ_KEEP=$keep DAGEIST_FUZZ_SEED=7 DAGEIST_FUZZ_CASES=8000
  rm -f "$keep/timeout.env"
  while :; do
    if [ -f "$keep/timeout.env" ]; then
      set -a; . "$keep/timeout.env"; set +a
      mv "$keep/timeout.env" "$keep/timeout.env.$(date +%s)"
    fi
    cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz \
      a_campaign -- --ignored --nocapture --test-threads=1 --exact
    [ -f "$keep/timeout.env" ] || break
  done
)
```

A case that disagrees is kept in the directory as `<seed>-<number>-<length>.case` when the run that
found it goes on, so a run that ended at a timeout after one has told it in its findings so far, and the runs
after it end without a failure: list the directory for such files, not only the last status.

The case that is about to run is written to `current.case` in that directory
first. To run one kept case again, and see what the tables predicted and Polars did,
name its file. A kept timeout is timed in the same way and ends the replay with the same
status:

```sh
DAGEIST_FUZZ_REPLAY=$PWD/target/tmp/allowed-fuzz/<file>.case cargo test --offline --locked \
  --profile measure -p dageist-polars-fuzz --test allowed_fuzz replay_a_case -- --ignored --nocapture
```

It prints the case, what the tables predicted of it and where, what Polars did and
where, the probe and what Polars said of it where the tables refuse a part and
Polars allows the step, which limits excuse the difference if there is one, and the
outcome. Name the file by its whole path, since the test runs from the crate's
directory.

A disagreement is a finding to settle, not to silence. Read it, run the case in
Polars by hand, and decide which it is:

- **A defect of the engine.** Write the failing test with the code it judges.
  The editor owns offers, the catalogue owns rules, and the native harness
  owns the table generator and Polars controls. Refresh the tables as
  [above](#refresh-the-tables-of-allowed-combinations) if they change. Keep the
  case as `crates/dageist-polars/fuzz/tests/allowed_fuzz/regressions/fixed-<what>.case`.
  The normal run replays it and expects it to check something.
- **A part Polars does not evaluate**: the tables refuse a part, and Polars allows
  the step because it never evaluates the part. The target settles it by itself: it
  asks Polars about the part with a probe, and counts the case as refused where
  Polars does not evaluate the part when the probe shows the tables right. The part
  is asked as it is written, and Polars refusing that for the tables' reason, at the
  refused call, settles it. Where that does not, the limits are asked next, and then
  the part apart from what surrounds it: the refused call on a column of the dtype
  that reaches it, and again with each literal it is given a column of its dtype; a
  join's key by itself as the key, and the refused call on a
  column as the key; for a refusal that is the target's own comparison of a
  call's plan with its rows (no refusal of Polars), the call on a column in the
  position the case holds it, which counts only with the evidence that Polars' plan
  and rows differ as the tables say, Polars refuses it there, and a call whose plan
  and rows agree and the column alone are allowed there; and, for a call the tables
  refused without knowing the dtype of an argument, whose reason is Polars' for
  another dtype, the part as written, where Polars refusing it at the refused call
  counts without the reason being compared, and the part before the call alone is
  allowed; and, for a refusal of Polars' own words inside a predicate of a condition that
  has an `otherwise`, which Polars drops where the values of the condition are one
  expression, the case with the last value of each condition made a fill forward of what
  it was, where Polars refusing it for the tables' reason shows that the predicate is one
  it skips, and, for a call judged by its parts as below, refusing it for any reason, with the
  same case allowed once the predicate that holds the refused call is made `false`; and, for a predicate that the rule that a condition's predicate be a `Boolean`
  refused where no column of its dtype can be asked or no column is to be had, as in a
  pivot's aggregate, the condition alone with what follows it removed, where Polars refusing
  it in the predicate, and allowing it with the predicate made `false`, shows that a sort key
  of one value or a fold to `true` is why Polars never evaluated it. A call that the tables
  judge by each of its values beside a companion, `replace`, `replace_strict`, `is_between`, `is_close` and `dt.replace`, counts when Polars refuses
  the part at the call, or in what the call is given, whatever words it uses, for the
  value the tables refused first is not always the one Polars meets; the limit for a
  literal asks the same of the case run again with columns, and for a comparison that
  follows the null literal accepts either the tables' reason or a refusal at the call or
  in what it is given. The replay shows the probe
  and what it showed. Where it does not settle a case, Polars allows the probe,
  refuses it for another reason or at another call, or the evidence is missing, and
  the case is one of the other kinds. Keep a case the probe settles as
  `regressions/stricter-<what it shows>.case`, which the normal run replays and
  expects to say so. Do not add a limit for it; a part Polars skips is not a limit
  of the tables, since the editor holds every part to its types. The probe is in
  `allowed_fuzz/probe.rs`; extend it where a part has no probe, with tests that
  Polars allowing the probe, refusing it for another reason, or refusing it at
  another call settles nothing, and that a refusal that a control meets too does not
  settle a mismatch. A part Polars skips is skipped for a cause, and the same part
  without the cause is evaluated: `allowed_fuzz/masks.rs` holds each cause with a
  case that differs from it in that alone, so that a part is not settled where the
  cause is not there.
- **A count that is the rows or one value by chance**: the tables refuse a count of values that
  the data or the arguments decide (the rules `values-meet-in-count` and `window-input-is-not-counted`,
  or `it cannot end here` for a count), and Polars allows the step because the count is the table's
  rows, or one value, as `head(10)` of three rows or `mode` of a column with one most common value is.
  The target settles it by itself: it reduces the step to the one item that holds the refused location, runs
  that item again on twelve rows, on four rows that tie, on three rows with a null in every column and with the
  argument that decides its count made 2,
  and counts the case as stricter by design where Polars refuses one of them for lengths. An item with
  counts at more than one location settles nothing, so report it. A sort key of one value that Polars drops is asked by the probe above,
  where the part alone is refused for lengths, and a part dropped whose count is by chance is asked of
  the part apart from the case. Keep such a case as `regressions/by-design-<what it shows>.case`, which
  the normal run replays and expects to say so. A count that stays the rows with any rows, as the most common
  values of the indices that sort a column, is no case of this: it is excused by the limit of a count no
  rows change, as the sample's rows, the controls above and nothing else make it the rows or one value, and a
  case that the limit does not excuse is for you to report, for the walk could know it.
- **A case the tables say they do not cover**, where the tables allow and Polars
  refuses, or Polars evaluates a part and accepts it (a literal it broadcasts, the
  nulls that the sample's rows leave), which the probes do not show. A finding of a
  campaign first becomes a cell or an axis of a grid on the shared helper, added in a commit
  that fails, and is then settled by a fix of the walk in the next one or by a `Known`
  line with a true reason; a kept case is no replacement for the cell. A limit is the answer
  only where a grid cannot express the cause: the data decide the outcome on rows the grid's
  sample cannot fix, Polars names refusals in a nondeterministic order, or the cause sits in the
  harness itself, and it has a control that Polars runs, never a match of the refusal's words alone. Add or
  extend a `Limit` in `allowed_fuzz/limits.rs`, with the sentence that says what
  the tables were not measured on, and say it in
  [the explanation](explanation.md#what-the-tables-are-checked-against). A limit
  excuses a case only where it is the cause, so where the feature it is about may be
  there beside another cause (a literal beside a part Polars skips), gate it on the
  case run again without the feature, as the limits for an `explode` and for a
  literal do, and show it with a case that has the cause and one that differs in
  that alone. A control that cannot be built, or that is the case itself, shows
  nothing, so the limit does not apply. Keep the
  case as `regressions/uncovered-<limit>.case`, which the normal run replays and
  expects the limit to excuse; every limit has one. A limit may have others, filed as
  `regressions/uncovered-<limit>--<what it shows>.case`, with `--also-<limit>` after
  it where another limit explains the case too.
- **A mistake of the generator** (a case that Polars refuses for what no table
  is about, such as a value that depends on the rows): correct
  `allowed_fuzz/generate.rs` and say why in a comment there.
- **The asker differing from the engine** (the finding `asker-differs-from-the-engine`
  of the property `asker-agrees-with-engine`, which is no disagreement between the
  tables and Polars): the target asks Polars about a step the walk refuses through
  `crates/dageist-polars/fuzz/src/ask.rs`, a copy of what the step engine builds, and for a case whose
  step the walk allows it asks the engine and the asker both and compares whether and where
  Polars refuses it, in what words and the dtype of every expression. The words of a refusal
  of the rows are compared with the values they name left out, and of the schema exactly.
  Read the two answers in the finding, replay the case, and find which of the two builds the
  step another way: the copy, if the engine's builder changed (`document/run.rs`, and the
  patterns and durations of `document/model.rs`), which then follows it; or a refusal of the
  engine that the asker lacks, which belongs in the asker if Polars panics without it. Add
  the case as a test in `allowed_fuzz/observe.rs` with the fix. Do not excuse it with a
  limit: a limit is about the tables, and the finding is about the target.

`DAGEIST_FUZZ_STRICT=1` makes the limits and the probe excuse nothing, which shows
what each one would otherwise report. The tally printed with `--nocapture` counts the
cases a limit excused and the cases refused where Polars does not evaluate the part,
and ends with the totals of the cases that agreed, that both the tables and Polars
refused for different reasons, that a limit excused, that were refused where Polars
does not evaluate the part, that a stricter rule refused and that disagreed, so a
limit that excuses most of what a campaign makes shows. A case refused by both for
another reason is no finding: the allowance is right, but Polars never judged what
the tables refused, so it is not counted as agreement, and its outcome names both
reasons.

## Build The Application And Its Engine Worker

For ordinary development, build the view and the separate worker from the
repository root, then run the host with its default features.

```sh
npm --prefix ui run build
cargo build --offline --locked --profile measure -p dageist-polars --bin dageist-polars-engine
cargo run --offline --locked -p dageist-tauri
```

Append `-- bridge` to the last command to serve the same application in a
browser. The host uses the executable given by the absolute
`DAGEIST_POLARS_ENGINE` path when set. Otherwise it looks for
`dageist-polars-engine` in the `measure` profile directory beside the host's
Cargo profile directory. With Cargo's default target directory this is
`target/measure/dageist-polars-engine`. Build both in the same target directory
when setting `CARGO_TARGET_DIR`. The location is worked out from where the host
executable is: the `measure` folder beside its profile folder. A host built
with `--target` is found with a worker built with the same `--target`. A host
moved out of its target directory looks for the worker beside its new location,
where there is none, so the worker does not start; set `DAGEIST_POLARS_ENGINE`
for it. A host with no folder two levels above it has no such location, and says
so. The host adds the platform's executable suffix to the worker's name.

The `measure` worker keeps line tables and symbols with release assertion and
overflow settings. To diagnose a panic with debug assertions and overflow
checks enabled, build the standalone worker in the default profile as below.
Set `DAGEIST_POLARS_ENGINE` to its absolute path when launching the host. The
client captures the worker's panic message on stderr.

For release, build the view and one application executable.

```sh
npm --prefix ui run build
cargo build --release --offline --locked -p dageist-tauri --features embedded-polars
```

Run `target/release/dageist`, or `target/release/dageist bridge` for the browser.
The application starts the same executable as `dageist engine polars` over
private pipes. This build needs no separate worker executable or
`DAGEIST_POLARS_ENGINE` setting.

## Check The Engine Worker

From the repository root, build a standalone worker in the default profile
when you need a debug executable:

```sh
pisct run --timeout-seconds 3600 -- cargo build --offline --locked \
  -p dageist-polars --bin dageist-polars-engine
```

With Cargo's default target directory, this writes
`target/debug/dageist-polars-engine`. If you set `CARGO_TARGET_DIR`, look for
`debug/dageist-polars-engine` under that directory. The worker speaks the engine
protocol over its pipes. Run the worker unit tests from the adapter's library
target, then the integration tests that launch the standalone executable.

```sh
pisct run --timeout-seconds 3600 -- cargo test --offline --locked \
  -p dageist-polars --lib engine_worker::
pisct run --timeout-seconds 3600 -- cargo test --offline --locked \
  -p dageist-polars --test worker_questions
pisct run --timeout-seconds 3600 -- cargo test --offline --locked \
  -p dageist-polars --test worker_panics
```

Cargo supplies the standalone binary path to the integration tests. They use
the portable client to negotiate with the worker and compare its results with
the in-process engine. `worker_panics` sends the calls Polars panics on of a size
or a count through the worker and holds that each is refused in a typed way and
that the worker goes on answering.

After building the view, check the host's early worker dispatch in both feature
modes.

```sh
pisct run --timeout-seconds 3600 -- cargo test --offline --locked \
  -p dageist-tauri --no-default-features --test worker_dispatch
pisct run --timeout-seconds 3600 -- cargo test --offline --locked \
  -p dageist-tauri --features embedded-polars --test worker_dispatch
```

To exercise bad worker output and process retirement through the client, run the
fixed-seed campaign with its controlled worker:

```sh
pisct run --timeout-seconds 600 -- cargo test --offline --locked \
  -p dageist-engine-client --test controlled_worker -- protocol_fuzz::
```

The same target holds every other transport test of the client as an ordinary
test, listed with `-- --list` and run alone by its name. The two tests that wait
a minute for a worker to close on idle are ignored; run them with
`-- --ignored`.

### Hold A Grid To The Real Worker

The grids hold the engine to Polars in this process. The application does not run the engine in its own process:
it runs it in a worker, over pipes, with Parquet files for tables. A grid's cells can also be judged a second
time by that worker ([`parity.rs`](../crates/dageist-polars/fuzz/src/parity.rs)). The worker runs the cell's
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
[#354](https://github.com/bj-data-eng/dageist/issues/354) tracks it.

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

The [grid procedure](#hold-a-rule-to-polars-with-a-grid) explains the rest of the tally and the thinning.

## Set Up The Python Polars Oracle

The oracle uses the released Python Polars for the tag pinned in
`vendor/polars`. Use GIL-enabled CPython 3.11 or later on arm64 macOS 11 or
later or on Windows x64. At the repository root, put the shared wheel
`polars-2.2.0-py3-none-any.whl` and the runtime wheel for your platform in
`tmp/python-polars-oracle/wheels/`.

- macOS arm64 uses `polars_runtime_32-2.2.0-cp311-abi3-macosx_11_0_arm64.whl`.
- Windows x64 uses `polars_runtime_32-2.2.0-cp311-abi3-win_amd64.whl`.

The [setup script](../crates/dageist-polars/fuzz/setup_python_oracle.py) pins
their names and SHA-256 hashes. It checks the vendored release tag and both
files before it creates a new virtual environment. It installs from the verified files with the package
index and dependency fetching disabled. On macOS, create the environment with
`python3`.

```sh
pisct run --timeout-seconds 300 -- python3 -I -B \
  crates/dageist-polars/fuzz/setup_python_oracle.py \
  --wheel-dir tmp/python-polars-oracle/wheels \
  --venv tmp/python-polars-oracle/venv
```

On Windows, run this from PowerShell with `python` pointing to a supported
interpreter.

```powershell
pisct run --timeout-seconds 300 -- python -I -B `
  crates/dageist-polars/fuzz/setup_python_oracle.py `
  --wheel-dir tmp/python-polars-oracle/wheels `
  --venv tmp/python-polars-oracle/venv
```

To verify an existing environment, run the check with that environment's
Python. It checks each package's version and local wheel provenance, checks
that Polars loads the native extension recorded by the pinned runtime wheel,
and runs a small Polars query. On macOS, the environment's interpreter is
under `bin/`.

```sh
pisct run --timeout-seconds 300 -- tmp/python-polars-oracle/venv/bin/python -I -B \
  crates/dageist-polars/fuzz/setup_python_oracle.py \
  --venv tmp/python-polars-oracle/venv --check
```

On Windows, the environment's interpreter is under `Scripts/`.

```powershell
pisct run --timeout-seconds 300 -- ./tmp/python-polars-oracle/venv/Scripts/python.exe -I -B `
  crates/dageist-polars/fuzz/setup_python_oracle.py `
  --venv tmp/python-polars-oracle/venv --check
```

## Check Builder Results Against Python Polars

[Set up the Python Polars oracle](#set-up-the-python-polars-oracle), then run
the ignored test from the repository root. Use the virtual environment's
absolute Python path.

```sh
DAGEIST_POLARS_PYTHON="$PWD/tmp/python-polars-oracle/venv/bin/python" \
  pisct run --timeout-seconds 1800 -- cargo test --offline --locked --profile measure \
  -p dageist-polars-fuzz --test python_builder_oracle \
  generated_documents_agree_with_released_python -- --ignored --exact --nocapture
```

In PowerShell on Windows, use the interpreter under `Scripts/`.

```powershell
$env:DAGEIST_POLARS_PYTHON = (Resolve-Path ./tmp/python-polars-oracle/venv/Scripts/python.exe).Path
pisct run --timeout-seconds 7200 -- cargo test --offline --locked --profile measure `
  -p dageist-polars-fuzz --test python_builder_oracle `
  generated_documents_agree_with_released_python -- --ignored --exact --nocapture
```

An ordinary test run leaves the oracle ignored. When requested, it fails if
the interpreter is missing or the released wheel installation cannot be verified.

The test writes the generated grid cases and the saved Orders category
document as Python and runs them in one isolated process. It compares ordered schemas, typed values in row order, and ordinary
Polars refusals. A refusal agrees when both sides refuse at the same stage.
For a refusal on rows, they must also agree on the planned schema.
The comparison keeps diagnostic wording out of equality.

The test prints a JSON census for every catalogue entry, including when a
comparison disagrees. A checked ID has at least one successful row comparison
and an explicit invocation of its Python API on the matching receiver. For example, a bare numeric argument
does not check a direct `polars.lit` call. An uncovered ID records the missing evidence. A disagreeing case earns no
credit. The test reports the case and both observations before failing. Save
the test output under `tmp/` to retain the census and any disagreements.

To cover another entry, add a deterministic case in the
[case supplier](../crates/dageist-polars/fuzz/tests/python_builder_oracle/cases.rs)
using the catalogue axes and the small World table. Include only the IDs the
case actually invokes. Extend the Python runner's receiver and typed value
support as the case needs it. Keep an ordinary refusal as a named negative
case. Report an observed difference with the case ID and both outcomes.

## Hold A Rule To Polars With A Grid

A random campaign draws a literal from a few values and a call from many, so it does not reach every
combination a rule is about: the edges of a dtype, a value written as a literal of another dtype than its own, every
call a key may hold. A grid crosses them all at once and has Polars judge every cell, so a gap is one named
cell and not one review round later. The
[explanation](explanation.md#grids-settle-what-a-campaign-does-not-reach) says what the grids hold.

A grid is built from two layers. The framework's mechanics are `dageist_fuzz::grid`, in
[`crates/dageist-fuzz/src/grid/`](../crates/dageist-fuzz/src/grid/mod.rs): axes of labelled choices, the
product of them, the threads that judge every cell, the `Known` lines and the tally. The engine's half is the
package `dageist-polars-fuzz`, in [`crates/dageist-polars/fuzz/`](../crates/dageist-polars/fuzz/src/lib.rs):
the judge of a cell (`judge`), the one table every grid runs on (`world`), the literals at the edges of every
class (`literals`), every context (`contexts`), and the axes the catalogue and the tables
give (`axes`). The grids are in `crates/dageist-polars/fuzz/tests/grids/`. A run judges every cell of
every grid:

```sh
cargo test --offline --locked -p dageist-polars-fuzz --test grids
cargo test --offline --locked -p dageist-polars-fuzz --test grids literal::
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
[how to hold a grid to the real worker](#hold-a-grid-to-the-real-worker). Every grid reports on its
`second judge` line how many cells the worker judged, or that worker parity was skipped.

### Write a grid

No grid lists a method, a parameter, a class, a table or a literal by hand. Each axis comes from the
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
   `literals::sign_and_dtype_of_integer` and `Column::kind`, so that a quick run still meets every kind of choice.
4. Judge every cell with `grid.judge(|point| question.judge(build(point)))`, where `build` returns the
   `Case` of the point or the words of why it cannot be built. The `Question` says which refusals answer
   it; ask `Depth::Rows` where the outcome depends on the rows (a strict cast of a value, a length, a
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
   that names an axis the grid does not have fails too. A disagreement is fixed, with a failing grid test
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
control that asks Polars alone in a child of the cells that bound what ends it, and asserts that Polars ends
it. Where the keys of a group by are held to what Polars gives of the same keys made a column, a cell has
a `reference`: the select that makes the keys a column, and a group by whose keys are not those values is
`Wrong`, the values Polars never wrote. The harness assumes that the test program can start itself again by
its own path, and that a child's standard output carries the lines the protocol marks with `@@` among the test
harness's own. A child that Polars ends is ended by a signal on Unix, which `ExitStatusExt::signal` reads, and on
Windows by an access violation (`0xC0000005`) or a fail-fast exception (`0xC0000409`), which its exit code
holds; any other exit status is a failure of the harness.

When a campaign finds a case that disagrees, reduce it as described above and then add it to a grid. The
value of its literal is a choice on the axis of the values; a call, a class or a context the grid does not
cross widens the axis that names it, which comes from the framework, so the grid holds the finding and every
neighbour of it, and the campaign need not find the next one.

### Ask Polars Only A Size You Have Counted

Polars builds a range, a repeat, a padding, a linear space and any column that a count or a length decides at once, and
refuses no size first. A probe that asks for a range of `Datetime` values by an interval that is too fine, or for a padding to a
length that is too long, can fill the memory of the machine it runs on. So before a probe, a grid or a test asks Polars of
such a call, in Python or through the engine:

1. Compute how many values, characters or fields the call makes, from the arguments, with no call to Polars: a
   range from its bounds and its step, a repeat or a padding from its count or its length, over the rows or the groups
   that evaluate it.
2. Ask only where that is under about a million values. A cell that makes more is judged from its count, and says so: in a
   grid it is a cell that is not asked, with a `Known` line that gives the reason.
3. Never run a batch of probes in parallel unless each of them is bounded this way.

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
[what Polars panics on](explanation.md#what-polars-panics-on-of-a-size-or-a-count) ask Polars of a plan they write by
hand with no check in it, in `crates/dageist-polars/fuzz/tests/grids/panic_support.rs`, because the plan the engine builds
holds the checks and the harness's own asker builds through the same functions. They run like any grid:

```sh
cargo test --offline --locked -p dageist-polars-fuzz --test grids zfill_width
cargo test --offline --locked -p dageist-polars-fuzz --test grids repeat_count
cargo test --offline --locked -p dageist-polars-fuzz --test grids group_keys
```

How much memory a query may take, and how many threads it may use, are not decided here: they are settings the engine's
worker is started with (issue #343), and Polars bounds its own memory by them.

## Check The Build Against The Polars Release

The engine builds Polars from `vendor/polars` with the same features, crate
patches, dependency versions and toolchain as the Python Polars release there.
That release is `polars-runtime-32`, the runtime a plain `pip install polars`
installs. Both the dependency API audit and the release check explicitly
select the host's `embedded-polars` feature. The release check compares
that host build with the Polars release:

```sh
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --check-release
```

Check the normal and build dependencies of both host configurations with:

```sh
cargo tree --offline --locked -p dageist-tauri --no-default-features --edges normal,build
cargo tree --offline --locked -p dageist-tauri --features embedded-polars --edges normal,build
```

The first graph excludes Polars and its adapter. The second includes the
adapter used for the release comparison.

The release check prints `dageist-tauri builds the crates of vendor/polars
as polars-runtime-32 does` and exits successfully when the builds match.
Otherwise it prints each difference and fails:

- a toolchain in [rust-toolchain.toml](../rust-toolchain.toml) other than the
  release's, or than the one the generator runs Cargo with;
- a Polars crate built with features the release does not turn on, or
  without features it does;
- a Polars crate only one of the builds compiles;
- a package a Polars crate uses at another version or from another source
  than the release, as when a crate patch in the root
  [Cargo.toml](../Cargo.toml) differs from Polars' own;
- a package Polars' crates use, compiled with features the release does not
  turn on, or without features it does. One program shares one copy of each
  package, so features another part of the program turns on reach Polars too.
  Only the Polars crates both builds compile count as users, not the Python
  binding's, and a package compiled both for the program and for build-time
  code is compared by the features of its copies together.

A few differences are expected, and the generator lists them in its source
with the reason for each:

- the Python binding's own features and crates, which connect Polars to
  Python;
- `objc2-exception-helper`, which a feature Tauri turns on in `objc2` adds;
- features Tauri turns on in packages Polars also uses, such as `url`'s
  `serde`;
- `std` in `ndarray` and the numeric crates it builds on, and the default
  features of `ndarray`, `num-complex` and `num-integer`, which `numpy`, used by
  the Python binding, turns on in the release.

A listed exception that no longer applies is reported too, so the list stays
current.

The check reads both builds for the platform it runs on, so a difference that
only another platform's build has is not covered.

## Move Polars To A New Release

`vendor/polars` holds the Polars source at the commit of one Python Polars
release tag, such as `py-2.2.0`. Python Polars and Polars' Rust crates are
released separately and from different commits, so a `py-*` tag is the only
source that matches a Python release. To move to another release, fetch its
tag into the submodule and check it out; `--depth 1` keeps the submodule
without history:

```sh
git -C vendor/polars fetch --depth 1 origin tag py-2.2.0
git -C vendor/polars checkout --detach py-2.2.0
git add vendor/polars
```

`git submodule status` then shows the new commit with the tag beside it, and
`git diff --cached --submodule=short` the commit it replaces. Then bring the
build into line with the new release:

1. Set the toolchain in [rust-toolchain.toml](../rust-toolchain.toml) and the
   generator's `RUSTDOC_TOOLCHAIN` to the one in
   `vendor/polars/rust-toolchain.toml`.
2. Copy the `hashbrown` and `tikv-jemalloc-sys` entries of `[patch.crates-io]`
   in `vendor/polars/Cargo.toml` into the root manifest, and add any new patch
   of a crate dageist builds.
3. List the features the release builds the `polars` crate with, and set them
   in [crates/dageist-polars/Cargo.toml](../crates/dageist-polars/Cargo.toml):

   ```sh
   cd vendor/polars
   cargo tree --offline --locked -p polars-runtime-32 -e normal --prefix none --format '{p}|{f}' | grep '^polars v'
   cd ../..
   ```

4. Run the [release check](#check-the-build-against-the-polars-release). It
   names every remaining difference. A package at another version than the
   release's is moved with
   `cargo update --offline -p <name>@<version> --precise <release version>`.
   A feature the Python binding turns on in a Polars crate directly is added
   to the engine's dependency on that crate, unless it only connects Polars to
   Python.
5. Check the engine's start-up against the new release. Read
   `vendor/polars/crates/polars-python/src/on_startup.rs` beside the engine's
   [start-up module](../crates/dageist-polars/src/startup.rs), which lists what it
   does of the release's start-up and what it leaves out, each with its reason.
   A part the release added that does not only connect Polars to Python is done
   in the module, in the release's order, with a test in
   [startup.rs](../crates/dageist-polars/tests/startup.rs); a part the release
   changed, moved or removed is changed the same way; and each part left out
   still has a reason in the module, whether it only connects Polars to Python
   or is one of the two that do not.
6. Build and test the engine, and [refresh the Polars audits](#refresh-the-audits-after-a-change).
7. [Refresh the tables of allowed combinations](#refresh-the-tables-of-allowed-combinations)
   and review them: Polars decides what each combination does, so a new release
   can allow what was refused and refuse what was allowed. Explain each changed
   outcome, and say whether each named rule still holds what Polars does not.
8. [Refresh the step report snapshots](#refresh-the-step-report-snapshots) and
   review them: they hold Polars' own error messages, which a new release can
   word differently, and the tables' verdicts on the steps of the sample.
9. A parameter the release renamed, moved or made keyword-only is held to the
   refreshed `api/polars/python.txt` by an engine test: the catalogue's
   keyword-only and starred marks are those of Python's signature.
10. Check the engine's settings against the release. Read
    `vendor/polars/crates/polars-config/src/lib.rs` for the variables that set
    the threads, the memory stop and the spill budget, their units and how
    they are parsed, and `vendor/polars/crates/polars-ooc/src/global_alloc.rs`
    for the words the allocator writes when it ends the process. The
    [launch environment](../crates/dageist-engine-contract/src/polars/environment.rs)
    names the variables and recognises the words; the adapter's
    [engine settings test](../crates/dageist-polars/tests/engine_settings.rs)
    and [memory stop test](../crates/dageist-polars/tests/worker_memory.rs)
    hold both to the release.

Update the tag and commit in the [reference](reference.md#vendored-sources),
and name the tag in the commit message.

To confirm that the pinned commit is the release's, compare it with the tag
on the Polars repository:

```sh
git submodule status vendor/polars
git -C vendor/polars ls-remote --tags origin py-2.2.0
```

The two commits are the same. A fresh clone fetches no Polars tags, so there
`git submodule status` shows the commit without its tag.

## Regenerate The Application Icons

`crates/dageist-tauri/icons/icon.svg` is the source of every raster icon. After
editing it, regenerate the icons with the Tauri 2 command-line tool, installed
as the `cargo tauri` subcommand. Only this procedure needs it. Unlike the other
procedures, it runs from the host's directory:

```sh
cd crates/dageist-tauri
cargo tauri icon icons/icon.svg -o icons
```

The tool also writes mobile and Windows Store icons that the desktop bundle
does not use. Remove them so `icons/` keeps only `icon.svg`, `icon.png`,
`32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.icns` and `icon.ico`:

```sh
rm -rf icons/android icons/ios icons/64x64.png icons/Square*.png icons/StoreLogo.png
```
