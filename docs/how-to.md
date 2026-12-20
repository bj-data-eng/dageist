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

After a change to a variant the step editor has to handle, such as a variant of an expression's root (`root`), a kind of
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
engine allows each method after, each root function an expression can have, each variant of an
expression's root (`root`), each step of the catalogue with each parameter it has, a refusal
for each cause and for each rule and stage the tables give a call, and an expression in each of the
45 contexts. The other tests of the module hold what
it holds against the engine's own tables, so a catalogue entry, a step, a parameter, a context or a
variant of `root` that no document holds fails there, naming it. Write the files, then run the view's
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

## Check Formatting

```sh
cargo fmt --all -- --check
```

The command prints nothing and exits successfully when all Rust sources are
formatted. [rustfmt.toml](../rustfmt.toml) also holds comments to 100 characters,
with options that need the pinned nightly toolchain; the API tool's own check
reads the same file.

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
