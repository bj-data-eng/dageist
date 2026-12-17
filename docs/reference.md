# Reference

The [engine wire contract](../crates/dageist-engine-contract/src/wire/mod.rs)
contains the shared frame and message types. The [worker design](explanation.md#the-wire-and-the-worker)
describes their encoding and how the client and worker use them.
The [client crate](../crates/dageist-engine-client/src/lib.rs) owns blocking questions,
lazy frame calls, working-row preparation, previews and subprocess supervision.
The [standalone executable](../crates/dageist-polars/src/bin/dageist-polars-engine.rs)
and the [release host](../crates/dageist-tauri/src/main.rs) call the same
[worker entry point](../crates/dageist-polars/src/lib.rs).
The worker also reads connected columns and parameters and describes input bindings.
It opens keyed table windows and stored Parquet tables and reports their metadata.
It streams Arrow blocks from both.
The worker and the direct sample generator share a file lock while publishing sample data.

## Packages And Workspace

The root [Cargo.toml](../Cargo.toml) declares `dageist` 0.1.0, Rust edition
2024, MSRV 1.99.1 and the MIT license. It forbids `unsafe` code for every
workspace member through `[workspace.lints.rust]`. The workspace uses
`default-members = ["."]`, excludes `vendor/`, and has one committed root
[Cargo.lock](../Cargo.lock). Its `[patch.crates-io]` applies the crate patches
of the Polars release in `vendor/polars`: Polars' forks of `hashbrown` and
`tikv-jemalloc-sys`. [rust-toolchain.toml](../rust-toolchain.toml) selects
`nightly-2026-09-01`, the toolchain that release is built with.

| Package | Path | Role |
| --- | --- | --- |
| `dageist` | [src/](../src/lib.rs) | Host-independent core library: the session that holds the graph, its layout and each transform's step document, [working the graph out](explanation.md#working-the-graph-out) through the engine, and the session [saved to a workspace](explanation.md#the-workspace-on-disk) through `dageist-workspace`, with the message each edit is committed with. It also owns the preparation of each transform's input, the capped working rows and the scheduler that keeps them current ([preparations](../src/preparations.rs)), and the stamps that decide whether a source file has changed ([source stamps](../src/source_stamp.rs)) the preparation uses. The host calls the preparation and repeats neither. Its tests read small files in [tests/corpus/](../tests/corpus/). |
| `dageist-graph` | [crates/dageist-graph/](../crates/dageist-graph/Cargo.toml) | [The graph](explanation.md#the-graph): its nodes, the references they read through, the layout of their boxes, the edits that change them and the checks those edits pass. Its node ids are UUIDs, made with `uuid`; it depends on no other crate, Polars included. Not published. |
| `dageist-engine-contract` | [crates/dageist-engine-contract/](../crates/dageist-engine-contract/Cargo.toml) | Shared schema, scalar, request and operation data, and the interface for Polars questions. Timezone names use the pinned `chrono-tz` database. Does not depend on Polars. Not published. See the [shared frame codec](../crates/dageist-engine-contract/src/wire/mod.rs) and compatibility digest. |
| `dageist-catalog` | [crates/dageist-catalog/](../crates/dageist-catalog/Cargo.toml) | The entries, parameter validation, measured classes, tables and rules shared between the editor and the native builders. Uses the engine contract and does not depend on Polars. Not published. |
| `dageist-editor` | [crates/dageist-editor/](../crates/dageist-editor/Cargo.toml) | Holds the step document, its editing and offers, the validation walk and its reports. The normal dependency graph uses the catalogue and contract. Its tests use a fake engine from `dageist-test-support` and no Polars; the comparison with native Polars is the harness's. |
| `dageist-polars` | [crates/dageist-polars/](../crates/dageist-polars/Cargo.toml) | Builds Polars calls and executes them against its pinned release. Owns scans, working windows, stored results, previews, Arrow blocks and native startup. Each executable that uses it declares the Polars allocator. The native access that only tests use is public only with its `test-util` feature, which is off by default and holds the builders of `sample` and `list.sample` to a sample with replacement of a thousand values. |
| `dageist-syntax` | [crates/dageist-syntax/](../crates/dageist-syntax/Cargo.toml) | [The text form](explanation.md#the-text-form)'s notation: a subset of Python's expressions read into a tree with line and column spans, refused by what it is beyond the subset, and printed back. Depends on no other crate, Polars included; its tests use `dageist-fuzz`. Not published. |
| `dageist-text` | [crates/dageist-text/](../crates/dageist-text/Cargo.toml) | [The text form](explanation.md#the-text-form) of a step document: a document written as Polars-style text, and text read back strictly against the catalogue through the engine's constructors. Depends on `dageist-editor`, `dageist-engine-contract`, `dageist-catalog` and `dageist-syntax`. Not published. |
| `dageist-pack` | [crates/dageist-pack/](../crates/dageist-pack/Cargo.toml) | [Versions stored as deltas](explanation.md#versions-stored-as-deltas): git packs whose objects are stored as deltas against bases the caller names, written and indexed through gix-pack. Depends on no other crate of this workspace, Polars included; its tests use `dageist-fuzz`. Not published. |
| `dageist-workspace` | [crates/dageist-workspace/](../crates/dageist-workspace/Cargo.toml) | [The workspace on disk](explanation.md#the-workspace-on-disk): a graph, its layout and its step documents as files in a git repository through gix, a commit for each save, a node's history, and packing through `dageist-pack` as it goes. Depends on `dageist-graph` and `dageist-pack`, not on Polars. Not published. |
| `dageist-fuzz` | [crates/dageist-fuzz/](../crates/dageist-fuzz/Cargo.toml) | Fuzz framework, ported from Surgeist's `surgeist-fuzz`: bounded generation, same-failure reduction, replayable failure evidence, process-isolated campaigns and exhaustive grids (`grid`). A workspace member outside `default-members`; no production crate depends on it. Its controlled author fixture is a standalone workspace with its own lock file, outside the product workspace. Not published. See its [README](../crates/dageist-fuzz/README.md). |
| `dageist-polars-fuzz` | [crates/dageist-polars/fuzz/](../crates/dageist-polars/fuzz/Cargo.toml) | What holds the engine to Polars: the one way Polars is asked of a step, the judge of a grid's cell, the world table, the literals, the contexts, the time-zone strings and the axes the catalogue and the tables give; the grids and the campaign target are its tests. A workspace member outside `default-members`, used by tests only; its library is outside the public API audits, which read the `crates/dageist-*` folders. Not published. |
| `dageist-test-support` | [crates/dageist-test-support/](../crates/dageist-test-support/Cargo.toml) | What the tests of several packages share, without Polars: the fake engine and scripted editor questions that record the range questions they are asked, the document JSON builders, a helper that runs a test body in a process of its own, an authored document made by the editor's edits, and the timing corpus, whose one copy the adapter's, the harness's, the editor's and the host's tests read. A development dependency only. Not published. |
| `dageist-tauri` | [crates/dageist-tauri/](../crates/dageist-tauri/Cargo.toml) | Tauri 2 host; builds the `dageist` binary. Not published. |
| `dageist-ui` | [ui/](../ui/package.json) | Private npm workspace for the React view; see [View Packages](#view-packages). |
| `dageist-api-generator` | [api/generator/](../api/generator/Cargo.toml) | Writes and checks the [public API audits](#public-api-audits). A workspace of its own with its own lock file, outside the product workspace. Not published. |

## Vendored Sources

| Path | Source | Pinned to |
| --- | --- | --- |
| `vendor/polars` | [pola-rs/polars](https://github.com/pola-rs/polars), as a shallow Git submodule declared in [.gitmodules](../.gitmodules) | Python Polars `py-2.2.0`, commit `08b2814ce6386c0efe0fea512912353f42a8b7b6`. |

The engine builds Polars from the submodule, with the features, crate
patches, dependency versions and toolchain of that release's
`polars-runtime-32`. The
[release check](how-to.md#check-the-build-against-the-polars-release) compares
the two builds.

## Public API Audits

Each audit lists one crate's public API, one line per item, as rustdoc JSON
describes it. The [audit procedures](how-to.md#check-the-public-api-audits)
check and refresh them.

| Audit | Crate |
| --- | --- |
| [api/public-api.txt](../api/public-api.txt) | The core, `dageist`. |
| [api/crates/](../api/crates/dageist-editor.txt) | Each `crates/dageist-*` crate that has a library. The host has only a binary and is not audited. |
| [api/polars/](../api/polars/polars-plan.txt) | `polars`, `polars-lazy` and `polars-plan`, with the version, the `vendor/polars` commit they are built from and the features a build of `dageist-tauri` resolves for each. `polars-plan` holds expressions and their functions, `polars-lazy` the lazy frame, and `polars` the preludes that re-export them. |
| [api/polars/python.txt](../api/polars/python.txt) | The Python API of the same release, each public method, property, operator and function traced through the binding to the Rust items it reaches, with a count of how many keep the Rust name, use another, are written in Python, or are not resolved. |

## Core API

| Item | Returns |
| --- | --- |
| `dageist::crate_name()` | The core's package name, `"dageist"`. |
| `dageist::crate_version()` | The core's package version. |

## IPC Commands

The host registers these commands in
[crates/dageist-tauri/src/main.rs](../crates/dageist-tauri/src/main.rs) and
defines the table commands in
[sample_table.rs](../crates/dageist-tauri/src/sample_table.rs). The view calls
them through the host package in
[ui/packages/host/src/](../ui/packages/host/src/tauri.ts).

| Command | Arguments | Result |
| --- | --- | --- |
| `core_identity` | None | `{ "name": string, "version": string }` from the core. |
| `operation_catalogue` | None | The engine's catalogue of operations with its English words: `{ "families", "dtypes", "listedDtypes", "comparisons", "entries" }`, `comparisons` the comparisons a test makes, in the order they are offered, each the `entry` that makes it and its `sign` from the language file, each entry with its identifier, family, shown name, hint, step head, accepted dtypes, laziness and parameters, each parameter with its `hint`, the note shown beside its name, the position that holds the expression it takes when a named position does, its Polars `default` as the engine reads it, the same as a setting (`defaultSetting`, or null where Polars decides or the parameter must be given) and `listedDtypes` the dtypes a document names by one word. The shapes are `CatalogueView` and the types beside it in [catalogue.rs](../crates/dageist-tauri/src/catalogue.rs) and [contract.ts](../ui/packages/host/src/contract.ts). |
| `graph` | None | The graph, worked out: `{ "revision", "layoutRevision", "nodes", "parameterDtypes" }`. Each node, after the nodes it reads, is `{ "id", "name", "kind", "summary", "slots", "newInput", "columns", "parameters", "file", "problems", "bounds" }`: `kind` is `source`, `transform`, `output` or `parameters`; each slot is `{ "slot", "takes", "from", "feeds" }`, with `feeds` the outputs that could fill it without closing a cycle; `newInput` is what may feed a new input of a transform; `columns` are what it gives or would write, or null; `problems` are words; `bounds` are where its box is and its size, or null. The shapes are `GraphView` and the types beside it in [graph.rs](../crates/dageist-tauri/src/graph.rs) and [contract.ts](../ui/packages/host/src/contract.ts). |
| `retry_engine` | None | `null` when worker readiness is verified. A failure returns the ordinary typed error view: `engineStopped` when the engine stopped again, `engineOutOfMemory` when it ran out of memory again, and `engineUnavailable` when it cannot be started. The view calls it from `retryEngine` in `ui/packages/host`, and the canvas and the steps window offer it as Retry beside a stopped engine. |
| `engine_memory` | None | The memory now, as strings for the view to show: `{ "machine": { "used": string, "total": string, "percent": number }, "engine": null | { "size": string \| null, "counted": string \| null, "limit": string \| null } }`. `percent` is what the machine uses, as an integer percentage from 0 to 100. `engine` is null while no worker is running; `size` is the worker process's size, `counted` what the engine counts as its own, null when the worker did not answer at once, and `limit` the memory it stops at, null when none is set. It starts no worker and does not wait for a query; the view calls it every two seconds while it shows the figures. See [how the memory is read](explanation.md#how-the-memory-is-read). |
| `edit_graph` | `revision`: the graph's revision; `edit`: one edit, tagged by `edit`: `add`, `remove`, `rename`, `setFile`, `connect`, `connectNew`, `disconnect`, `addInput`, `removeInput`, `setParameter` or `removeParameter` | `{ "kind": "edited", "graph", "added" }` with the graph at its new revision and the node an `add` added, or `{ "kind": "refused", "revision", "message" }` when the graph refused it. A revision the graph is not at is `stale`, and a node id, input or parameter that is not a name of its kind is `unknownName`. |
| `set_node_bounds` | `revision`: the layout's revision; `node`: a node id; `bounds`: `{ "x", "y", "width", "height" }`, the size null until it is resized | `{ "layoutRevision" }`. The layout counts its revisions apart from the graph. |
| `open_workspace` | `folder`: the folder of a workspace on disk | The graph of the workspace opened, as `graph` reports it. The host reads the workspace's latest commit and holds it in place of the one it held, which it closes and packs whole; a folder that holds no workspace fails and leaves the one held. The session starts at a revision no view of the workspace let go holds, so an edit from such a view is `stale`. |
| `choose_file` | `purpose`: `"open"` or `"save"` | `{ "path", "format" }` for the file the system's dialog chose, `format` being `parquet` or `csv` from its extension, or null when the dialog was cancelled. The window opens it with Tauri's dialog plugin; the bridge runs it on its main thread. Defined in [dialog.rs](../crates/dageist-tauri/src/dialog.rs). |
| `choose_folder` | None | The folder the system's dialog chose, as a string, or null when the dialog was cancelled. It opens as `choose_file` does. |
| `node_inputs` | `node`: a transform's id | What the transform is connected to: `{ "source": { "name": string, "from": Origin, "columns": Field[] }, "inputs": Input[] }`, where a `Field` is `{ "name": string, "dtype": string }` with the engine's short dtype name, such as `Datetime(us)`, and an `Origin` says what supplies it to the node: `{ "kind": "node", "name" }` for the table a node gives, `{ "kind": "column", "node", "column" }` for one column of it, or `{ "kind": "parameter" }` for a value set on the graph itself. An `Input` is a `table` with its columns, a `value` with its dtype and `value`, or a `list` with its dtype and `values`, each with its `from` and by the name a step document uses for it, in the order of their names. A value is written as Polars writes it and is `null` where it is null; `values` is `{ "shown": [string or null], "more": number }`, the first four values and how many follow them. |
| `node_document` | `node`: a transform's id | What the session holds of the transform's steps: `{ "revision": number, "graphRevision": number, "document", "run" }`. `graphRevision` is the revision of the graph whose inputs the report was made from. `revision` is an integer that goes up by one with each edit. A host starts at the milliseconds since the Unix epoch when it started, not at 1, so that a page that outlives its host does not hold a revision the next host is at, as long as edits are slower than a millisecond and the clock does not step back. `document` is `{ "steps": [{ "id", "call" }] }`, each `call` being `{ "entry", "arguments": [{ "parameter", "value" }] }` with the arguments in the order they were given, and each `value` an `ArgumentView` tagged by `kind` (`expression` with its first call as `root` and its methods as `methods`, `columns`, `field` with the name of a field of a struct, `integer` and `float` with the string the engine shows the value as, `string`, `boolean` for a Boolean, `choice`, `dtype`, `duration`, `pattern`, `timeZone`, `table`, `path`, `pairs` or `list`); no integer or float is sent as a JSON number. `run` is the engine's report of running the document on its working rows, as `{ "source", "steps" }`, where `source` is the columns of the table the steps start from. One report for each step: its `id`, what it works on in a few words as `summary`, whether it is `lazy`, its `outcome` (`valid` with its columns and `changes`, the columns it `added` or `replaced`, `refused` with its location (`location`), its `cause` and its `case`, `incomplete` with the location of what is still to be picked, or `notRun` with the step that blocked it), its `count` (`counted` with the rows it `received` and `kept` on its working rows and, for each column it changed, the first values written as strings with how many `more` follow, `notCounted` where no rows were run, `notReached` with the step that `failed` where Polars accepts the step and an earlier step failed on the rows, or `failed` with Polars' reason where it could not run the step on the rows), the dtype of each expression after its first call and after each method, what the tables of allowed combinations say of each call, with the context each call stands in and what it follows (`insertionPoints`) and, in `fields` beside them, the struct each of those follows as `{ "dtype", "fields" }`, the dtype as the engine writes it with the name and dtype of each field where the walk knows them, or null where the value is no struct, and `atDefault`, the locations of its arguments, its own and those of the calls inside its expressions, that are what their parameter holds when it is not given. A refusal holds its `source`, its whole `reason`, which a list shows the first line of, and the reason's parts, each null where it has none: `statement`, a rule's statement or dageist's own words that begin a reason of Polars, `detail`, dageist's own words of the case after the statement, such as a rule's clause, and `polars`, Polars' or Python's own error. The `case` of a refused outcome and of the walk's refusal is what the refused call was applied to, as `{ "text", "dtype" }`: the expression before a refused method, or the whole expression where it may not end where it does, written on one line as the text form writes it, with the dtype it was built with or the class the walk reports there; a refused function that an expression begins with, as written, with no dtype; a column name in a list of column names given as an argument of the step's own call, or such a list of one name, as written, with the dtype of the column of that name in the table the step receives (the columns of the last valid step before it, or the source's for the first step), or with no dtype where that table has no column of that name; the name of the parameter, with no dtype, where the location is a list of several column names, a list of column names elsewhere, such as the `name` of a `polars.col`, or an item of one, or holds no expression; and null where the location is the step itself. A location (`location`) is a step and the path down from it, a list of segments (`parameter`, `item`, `key`, `value`, `root` for the first call, `method` for a method), the same shape in the document, the report and an edit. The shapes are `DocumentStateView` in [document.rs](../crates/dageist-tauri/src/document.rs), `RunView` in [report.rs](../crates/dageist-tauri/src/report.rs) and the types beside them in [contract.ts](../ui/packages/host/src/contract.ts). |
| `edit_document` | `node`: a transform's id; `revision`: the revision the edits were made against; `edits`: a list, never empty, of the edits to make as one, a single edit being a list of one, each one of the thirty-one edits of the engine's editing API, tagged by `kind`: `addStep`, `swapStep`, `removeStep`, `moveStep`, `setArgument`, `clearArgument`, `addOption`, `setForItem`, `insertItem`, `removeItem`, `moveItem`, `insertPredicate`, `insertGroup`, `groupItems`, `ungroupItem`, `swapGroup`, `insertCase`, `removeCase`, `insertPair`, `removePair`, `movePair`, `setRoot`, `setRootFunction`, `wrapExpression`, `insertMethod`, `swapMethod`, `removeMethod`, `moveMethod`, `insertGroupCall`, `swapGroupCall` and `removeGroupCall`, each naming the location it works on and what it needs; a value is a `ValueRequest` tagged by the kind of value, as the catalogue gives the parameter's | `{ "status": "edited", "revision", "graphRevision", "document", "run" }`, the document as it is after every edit of the list at its new revision, which moved once, with the report of running it, or `{ "status": "refused", "revision", "index", "location", "problem", "message" }`, where the engine refused the edit at `index` of the list, counting from zero, and none of the list was made: the location (`location`) it names, a `problem` tagged by `kind` from a closed list (`noStep`, `stepChanged`, `absent`, `doesNotFit`, `wrongLocation`, `notPerItem`, `noDefault`, `outOfBounds`, `unknownEntry`, `notAStep`, `takesNoExpression`, `notAGroup`, `notACondition`, `cannotAdd`, `needsValue`, `refused`), the engine's words, and the revision, which is unchanged. The edits are made in order on a copy of the document, each on the document the one before gave, and the copy is kept only if every one is made. A list made against another revision is not an answer but a failure of kind `stale`; nothing changes. A list with no edit is a failure. A location in an edit names its step by both its `stepIndex` and its `stepId`, and a request whose location lacks either is not an edit: Tauri refuses it and the bridge answers a `400`. A request that names an entry or a dtype the catalogue lacks is a failure too. The edited document is held, and its revision moved on, only once the report of running it has been made, and the check of the revision and the edits are made together, so of several lists made against one revision exactly one is made and the others are `stale`. |
| `offers_at` | `contextPositions`: the context positions that hold the expression, outermost first, each `{ "kind": "outer" or "nested", "name" }` by the tables' words; `after`: what it has so far, as the walk reports it | The engine's offers in that context, after what the expression has so far: `{ "insertionPoint", "entries" }`, with one entry for each call that stands in an expression, ordered by identifier, with its `verdict` (allowed with its result, result length and whether the expression may end, or refused with who refused and why) and the `argument` a method that may stand starts with, the first parameter it starts without (`leftOut`) and the `unsetParameters` it starts with to be given. Shapes are `OffersView` and the types beside it in [offers.rs](../crates/dageist-tauri/src/offers.rs) and [contract.ts](../ui/packages/host/src/contract.ts). |
| `candidate_fits` | `rootContextPositions`: the context positions that hold the expression a candidate would be the first call of, or null; `argument`: `{ entry, parameter, insertionPoint }` for the argument of a method, or null; `candidates`: columns (`column`) and connected inputs by their short dtype name | `{ "fits": [...] }`, one for each candidate in order: `judged` with the dtype the engine gave it and its verdict, or `unjudged` with why the tables say nothing of it. |
| `read_literal` | `text`: the string entered; `target`: what it is entered for, `{ "kind": "expression" }`, `{ "kind": "value", "type": "integer", "float", "string", "date", "any" or "anyorlist" }`, `{ "kind": "duration" }`, `{ "kind": "pattern" }`, `{ "kind": "timeZone" }` or `{ "kind": "path" }`; `rootContextPositions` and `argument`: the slot, as for `candidate_fits`, or null for both | `{ "readings": [...] }`, each way the engine reads the string in the order the slot offers them: `read` with the `literal` the document would hold (`integer`, `float`, `string` for a string or `boolean` for a Boolean, with its `value` and the `shown` words the engine writes it with, or `list`, with the literals of its `items` and its `shown` words), its `dtype` or null, and its `fit` in the slot (as one of `candidate_fits`) or null, or `unread` with the `reason` the string is not what it was entered for. An empty string has no readings. Rules are in [How an entered string is read](explanation.md#how-an-entered-string-is-read). |
| `option_offers` | `entry`: an identifier; `chosen`: options already set, `{ parameter, word }` | `{ "options": [...] }`: each Boolean and choice option with its default word, the `starter` word it starts with when it is added (the first that is not the default and that Polars allows beside the options chosen, or null), the `stuck` refusal that says why it cannot be added where it has no starter, and every word it may be set to, with Polars' refusal beside the options chosen, or null. |
| `step_entries` | `columns`: the names of the columns of the table a step is added to, in order; `tables`: the names of the connected tables | `{ "entries": [{ "entry" }] }`: each step of the list that can be added to such a table, ordered by identifier. What a new step holds is the engine's to say when it is added, as an `addStep` edit. The shapes are `StepEntriesView` in [offers.rs](../crates/dageist-tauri/src/offers.rs) and [contract.ts](../ui/packages/host/src/contract.ts). |
| `rows_after_step` | `node`: a transform's id; `revision`: the revision of the document; `step`: a step's identifier; `limit`: how many rows, at most 1,000 | `{ "columns": Field[], "rows": [[string or null]] }`: the rows after that step of the document at that revision, run on its working rows, each cell written as a string by the engine and a null as `null`. A revision that is not the current one is a `stale` failure. |
| `open_sample_window` | `keys`: how many whole keys to hold in memory, at most 50,000 | `{ "rows": number, "columns": [{ "name": string, "dtype": string, "numeric": boolean }], "figures": { "rows", "columns", "opened" } }` for the working window: `numeric` says whether the column has a numeric dtype, and `figures` has the row count (`2,552 rows`), the column count (`300 columns`) and the time the host took to open the table (`12.3 ms`) written as strings. |
| `open_sample_result` | None | The same shape for the whole sample, opened where it is stored without loading it. |
| `table_block` | `offset`, `length`: the rows, at most 10,000; `columns`: the column names, each once, or an empty list for all | That block of whichever table is open, as the raw bytes of a [frame](#the-block-frame), not JSON. Rows out of bounds are left out. |
| `open_view_window` | `name`: which window, `"steps"` | `null`. Opens that window, or brings it forward when it is already open. Defined in [windows.rs](../crates/dageist-tauri/src/windows.rs). |

The windows also talk to each other without the core. The host package sends a
message as a Tauri event named `dageist:<topic>`, and every other window that
listens to the topic receives it. The host holds the steps. A window that has
made an edit says on the `document` topic which revision it is at, and the other
windows ask for the document again; a `selection` topic carries which step is
chosen.

The node commands are defined in [node.rs](../crates/dageist-tauri/src/node.rs)
and the graph commands in [graph.rs](../crates/dageist-tauri/src/graph.rs),
over plain functions that answer without Tauri, so another host can serve the
same views. The node commands name a transform of the graph by its id; what
its steps run on is what working the graph out binds to its inputs, and their
working rows are the first 10,000 rows of the table they start from. The core's
session holds the graph, its layout and each transform's document with its
revision; the host keeps it as managed state, and the bridge keeps it for as
long as it runs. The application opens on the
[sample workspace](explanation.md#the-sample-workspace), unpacked from the files
the build embeds into the application's data folder the first time. An edit
and the rows after a step name the revision they are for. The engine formats every cell and names every dtype, so
the view formats no value, and the host has no Polars of its own.

A command that fails rejects with `{ "kind": string, "message": string }`. The
kind is one of a closed list the view decides on, and the message is for a
person: `noSuchStep` (the document has no such step), `notRun` (a step before
the one asked for was refused), `refused` (the step asked for was refused),
`limit` (more was asked for than the command's window holds), `stale` (the
document is at another revision than the one the request was made for),
`unknownName` (an entry or a parameter the catalogue lacks,
or a path down to an expression that starts at no position of a step; a position
or a dtype the engine has no word for is no argument, which Tauri refuses with
its own message and the bridge with a `400`), `engineStopped` (the engine stopped, or a handle the
command held belonged to an engine that ended; asking again, after `retry_engine` where the
engine stays stopped, can succeed), `engineOutOfMemory` (the engine's worker passed the memory it is
launched to stop at, and ended; asking again after `retry_engine` can succeed, and the same work can
run out of memory again), `engineUnavailable` (the engine cannot be started, because
it is incompatible with the application or lacks a capability it needs; asking again cannot
help) and `failed` (anything else). The bridge answers a
failed command with the same object. The view's hosts reject with a `HostError`
that carries the kind; arguments of the wrong type are rejected by Tauri with
its own message, which the view takes as `failed`. The first call to
either open command generates the sample table, about two million rows of 300
columns and 2 GB of Parquet, into a `documents-…` folder in the application cache
(`~/Library/Caches/io.github.bj-data-eng.dageist/` on macOS). Later calls reuse
it; delete the folder to reclaim the space. The sample is written beside that
folder and moved into place when it is complete, and within one running
application only one command generates it at a time. Two copies of the
application generating at once are not guarded against.

## The Block Frame

`table_block` answers a block as a frame, so that the view shows the number of
each row and a report of the block without writing either. It is defined in
[block.rs](../crates/dageist-tauri/src/block.rs) and read in
[decode-block.ts](../ui/packages/host/src/decode-block.ts).

| Part | Contents |
| --- | --- |
| Length | Four bytes: the length of the header, as a big-endian unsigned 32-bit integer. |
| Header | UTF-8 JSON, an object of exactly `numbers` and `report`. `numbers` is the number of each row of the block, counting from 1, as a string with a comma between groups of three digits, such as `1,234`; it holds a number for each row the block has, and none for rows out of bounds of the table. `report` is the block in a line: `140 rows × 17 columns · 38.2 KB · built in 6.2 ms`, with its rows, its columns, the size of its Arrow bytes and the time the engine took to write them. |
| Arrow | The block as an Arrow IPC stream to the end of the frame. It has the columns asked for, in the order asked, or every column when none were asked for, and every one is a string column: a cell is written by Polars as the step editor's previews write it, so `2026-03-02`, `1d 7h 25m` or `[1, 2]`, and a null is a missing cell. |

The figures are written in [figures.rs](../crates/dageist-tauri/src/figures.rs):
a count with commas, a size in bytes, kilobytes or megabytes (1,024 to the
unit, one decimal), and a time in microseconds, milliseconds or seconds (one
decimal). They are English: commas between groups of three digits, `row` and
`rows`, `KB` and `MB` for multiples of 1,024 bytes, and `µs`. Another language
or number convention is not written yet. The view refuses a frame whose header is not that object, whose
Arrow stream cannot be read, whose columns are not the ones asked for or are
not string columns, or whose rows are not as many as the header has numbers.

## The Bridge

`dageist bridge [--port N]` serves the commands above, offers included, except
`open_view_window`, to a browser over HTTP, for the development server's
browser preview. It is defined in
[bridge.rs](../crates/dageist-tauri/src/bridge.rs) over the same functions the
Tauri commands call, and its command line is read in
[cli.rs](../crates/dageist-tauri/src/cli.rs). `dageist` with no arguments opens
the application; any other command is refused with the usage. The bridge opens
no window and starts no Tauri, listens on `127.0.0.1` only, and prints
`dageist bridge listening on http://127.0.0.1:<port>` when it is ready. The port
is 7878 unless `--port` gives one; `--port 0` lets the system choose.

| Part | Behaviour |
| --- | --- |
| Request | `POST /bridge/<command>`, with `Content-Type: application/json` and the command's arguments as a JSON object by their Tauri names, `{}` for a command that takes none. The arguments are `deny_unknown_fields`. Only `Content-Length` bodies up to 8 MiB are read; a request is one per connection. |
| `200` | The command's JSON with `Content-Type: application/json`; for `table_block`, the bytes of the block's [frame](#the-block-frame) with `Content-Type: application/vnd.dageist.block`. |
| `422` | A failed command returns `{ "kind": string, "message": string }`, the same error view as the Tauri command. |
| `400` | The request or its body is not a request or the command's arguments: `{ "message": string }`. |
| `403` | The `Host` header is missing, or is not `127.0.0.1` or `localhost` with the bridge's own port. |
| `404` | The path is not `/bridge/<command>` of a served command, including `open_view_window`. |
| `405` | The method is not `POST`; the answer carries `Allow: POST`. This is also what a preflight (`OPTIONS`) gets. |
| `413`, `408`, `501` | The head or the body is too long; the whole request took the client more than 30 seconds, or 10 seconds passed between two of its reads; or the body has a transfer encoding, which the bridge does not take. A client that takes the answer for more than 60 seconds is closed on. |
| `415` | The content type is not `application/json`, with or without parameters such as `charset`. |
| Every answer | `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, `Connection: close`. No `Access-Control-*` header is ever sent. |

A connection whose peer address is not loopback is closed without an answer.
The checks run in the order of the table's `403`, `404`, `405`, `415`, `400`,
and no command runs before all pass. Each answer is a view that Tauri's IPC
would give, so the snapshots in
[ui/packages/host/fixtures/](../ui/packages/host/fixtures/step-report.json) hold
for both.

The bridge keeps the sample gate and the open table for as long as it runs,
as the application keeps them as managed state, and reads and writes the sample
in the application's cache folder. It finds that folder from the platform's
cache folder and the identifier in `tauri.conf.json`, as Tauri does. A test
holds the two equal. On Windows, builds with `embedded-polars` use the console
subsystem for redirected worker pipes. Builds without that feature use
`windows_subsystem = "windows"` when debug assertions are disabled. The
`embedded-polars` console was checked on Windows. [Windows parity](https://github.com/bj-data-eng/dageist/issues/204)

In the view, [bridge.ts](../ui/packages/host/src/bridge.ts) is the bridge host:
it posts to `/bridge/<command>` on the page's own origin, and
[vite.config.ts](../ui/apps/desktop/vite.config.ts) forwards `/bridge` to
`127.0.0.1:7878`, or to the port in `DAGEIST_BRIDGE_PORT`, with the target's
`Host`, so that the forwarded request passes the checks above. That rewrite
means the bridge's `Host` check does not protect the forwarded path. Through
the development server, and through `vite preview`, which forwards the same
path, safety rests on Vite's own `Host` check, limited by `server.allowedHosts`
and `preview.allowedHosts` to `localhost` and `127.0.0.1` (Vite also always accepts an
IP address and a name under `.localhost`), and on the bridge's
content-type rule with `cors: false`.

A manual check: with the bridge and the server running, this request is answered
`403` by Vite, not by the bridge, and the same command without the `Host` option
is answered `200`:

```sh
curl -i -X POST -H 'Content-Type: application/json' -H 'Host: other.example:5173' -d '{}' http://localhost:5173/bridge/core_identity
```

## Host Configuration

[crates/dageist-tauri/tauri.conf.json](../crates/dageist-tauri/tauri.conf.json)
sets the following:

| Setting | Value |
| --- | --- |
| Bundle identifier | `io.github.bj-data-eng.dageist` |
| View | `../../ui/dist`, embedded at compile time; build it with `npm --prefix ui run build` first |
| Global API | `app.withGlobalTauri` is `true`, which injects `window.__TAURI__` |
| Main window | Label `main`, title `dageist`, 1440×900, minimum 960×600, dark theme |
| Steps window | Label `steps`, title `dageist · steps`, 1180×820, minimum 820×520, dark theme. It loads the view's page as `index.html?window=steps` and is opened by `open_view_window`, not at startup. It closes when the main window does. |
| Minimum macOS | 13.3, the first version whose system WebKit supports the CSS that Tailwind CSS 4 emits |
| Content security policy | Same-origin scripts, styles and images, plus `data:` images and the IPC channel |

[crates/dageist-tauri/capabilities/default.json](../crates/dageist-tauri/capabilities/default.json)
grants the `main` and `steps` windows the `core:default` permission set, which
includes sending and listening to events.

## View Packages

The view is an npm workspace rooted at [ui/package.json](../ui/package.json).
Every package is private and is consumed as TypeScript source.

| Package | Path | Role | May depend on |
| --- | --- | --- | --- |
| `@dageist/desktop` | [ui/apps/desktop/](../ui/apps/desktop/src/App.tsx) | The shell: picks the host, composes the features, owns the page, the bundler configuration and the design tokens. | Every package below and React |
| `@dageist/host` | [ui/packages/host/](../ui/packages/host/src/contract.ts) | The contract of every IPC command, the decoders that read what the host sends, a block's Arrow stream included, and the two hosts: over Tauri, and over the [bridge](#the-bridge) in a plain browser. | flechette |
| `@dageist/design` | [ui/packages/design/](../ui/packages/design/src/index.ts) | Primitive components: `Token` (a word that can be pressed), `SyntaxUnit`, `Picker`, `MultiPicker`, `OfferList`, `TokenInput`, `Popover`, `Hint`, `Peek`, `ToggleButton`, `Panel`, and `blocks.css`, the styles of the words a step is written in. `Popover` is placed by Floating UI. | Floating UI, React, React DOM |
| `@dageist/steps` | [ui/packages/steps/](../ui/packages/steps/src/StepsWorkspace.tsx) | The steps of a transform: the editor, which draws the document the host holds and sends each edit with the revision it was made against, the reading of the document's shapes, the preparation of the engine's report for display, the scheduling of the lists' requests, the preparation of the engine's offers, the functions that decide what the editor can do with each part of an expression it draws and which control a parameter gets, and the declared gaps with the grid test that checks them, the main window's table with its list of steps, and the window the steps are edited in. | `@dageist/design`, `@dageist/host`, dnd kit, React, React DOM |
| `@dageist/table` | [ui/packages/table/](../ui/packages/table/src/TableViewer.tsx) | The table viewer: fetches blocks of string columns and draws only those, with the lines it writes under its heading. | `@dageist/design`, `@dageist/host`, React |

| File | Contents |
| --- | --- |
| [ui/apps/desktop/index.html](../ui/apps/desktop/index.html) | The page Vite builds from. |
| [ui/apps/desktop/vite.config.ts](../ui/apps/desktop/vite.config.ts) | Bundler settings; the bundle is written to `ui/dist/`. |
| [ui/apps/desktop/src/styles.css](../ui/apps/desktop/src/styles.css) | Tailwind entry, the colour and font tokens, and the declarations of the two typefaces. |
| [ui/apps/desktop/public/fonts/](../ui/apps/desktop/public/fonts/) | The typefaces the view is set in, each with the licence it comes under, copied into the bundle as they are: Inter for everything that is not code or data, and JetBrains Mono for code and data. |
| [ui/packages/host/src/decode.ts](../ui/packages/host/src/decode.ts) | The readers every decoder is made of. A decoder reads what the host sent, which is `unknown`, and returns it typed or refuses it with a `DecodeError` that names the location, such as `$.steps[3].outcome.status`, and the reason. Objects are closed: a missing field, a field the contract lacks and a tag it does not name are refused. [decode-catalogue.ts](../ui/packages/host/src/decode-catalogue.ts), [decode-node.ts](../ui/packages/host/src/decode-node.ts) and [decode-run.ts](../ui/packages/host/src/decode-run.ts) read the catalogue, a node's inputs with the rows after a step, and the report of a run, and [decode-sample.ts](../ui/packages/host/src/decode-sample.ts) the core's identity and the shape of the sample table, and [decode-block.ts](../ui/packages/host/src/decode-block.ts) a block's frame, refusing a header, an Arrow stream, columns or rows that are not what was asked for. The closed lists of words they read are constants in [contract.ts](../ui/packages/host/src/contract.ts). |
| [ui/packages/host/test-support/](../ui/packages/host/test-support/tamper.ts) | Test support that is not part of the package's source: copies of a fixture with one thing changed, to see what a decoder says of a value the host does not send, the reader of a block fixture and the reader of the corpus's files. The compiler settings include it. |
| [ui/packages/host/fixtures/](../ui/packages/host/fixtures/catalogue.json) | Snapshots of what the host's commands return, which the decoders' tests read, and which the bridge's tests compare the bridge's answers with: `catalogue.json`, `node-inputs.json`, `node-document.json` (what `node_document` gives for the document-timing sample), `edit-edited.json` and `edit-refused.json` (what `edit_document` answers for an edit made and for a list of two whose second edit the engine refuses), `step-report.json` (the document-timing steps), `step-report-refused.json` (a step the tables refuse, with the words recorded of Polars, and the step after it), `step-report-incomplete.json` (a step with something still to be picked and the step after it), `step-rows.json`, `offers-root.json`, `offers-value.json` and `offers-condition.json` (the offers for the first call of an expression in a `select`, after a timestamp and after `then`), `fits-root.json` and `fits-argument.json` (the fits of columns and inputs as the first call of a predicate and as `dt.offset_by`'s argument), `literal-expression.json`, `literal-root-and-argument.json`, `literal-integer.json`, `literal-date.json`, `literal-unread.json`, `literal-boolean.json`, `literal-list.json`, `literal-list-unread.json` and `literal-sample-values.json` (how the string entered is read: `1.5` for `dt.offset_by`'s argument, and for `shift`'s argument where it is also the first call of a filter's predicate, `12` for an integer, `10-03-2026` for a `Date`, `1x` for a duration, `True` for an expression, `[1, 2]` for the values `is_in` looks up, and a list of integers and strings; and how the integer, float and string literals of the editor's starting steps are read, which those steps are tested to hold), `options.json` (the options of a join beside a cross join), `step-entries.json` (which steps can be added on the sample node's columns and tables), `offers-grid.json` (every call in every context, after every state of the expression so far, one bit for each entry, in words of 32 bits), `step-report-variants.json` (a report the host builds by hand to hold the variants no real document gives together), the five `corpus-*.json` files (step documents the engine made by its own edits, each with the report the host gives it) and `table-working-window.json` and `table-result.json` (the shape of an opened working window and stored result, with its figures at a fixed open time), `table-block-working-window.json` and `table-block-result.json` (a request for a block and the frame the host answered, in hexadecimal, at a fixed build time) and `memory.json` (the views of the machine's and the engine worker's memory, from readings the test builds by hand) and `vocabulary.json` (the words of every closed list, the failure kinds included, from the engine's own lists of variants, which the decoders' tests compare their word lists with). Generated by host tests; [refresh the catalogue snapshot](how-to.md#refresh-the-catalogue-snapshot), [the step report snapshots](how-to.md#refresh-the-step-report-snapshots) and [the memory snapshot](how-to.md#refresh-the-memory-snapshot), never edit them. |
| [ui/vitest.config.ts](../ui/vitest.config.ts) | Vitest settings: it runs the `*.test.ts` files under `apps/*/src` and `packages/*/src` in Node. |
| [ui/apps/desktop/public/pieces/](../ui/apps/desktop/public/pieces/index.html) | The Pieces page: a prototype of how the step editor is drawn, in plain HTML, CSS and JavaScript, copied into the bundle as it is and shown in the Pieces tab. |
| [ui/tsconfig.json](../ui/tsconfig.json) | Strict compiler settings for every package's `src/` and `test-support/`; emits nothing. |
| [ui/tsconfig.node.json](../ui/tsconfig.node.json) | Strict type checking of the Vite and Vitest configurations; emits nothing. |
| [ui/.oxlintrc.json](../ui/.oxlintrc.json) | Lint rules: the `correctness` and `suspicious` categories plus the listed rules, all as errors, with type-aware, React and accessibility rules enabled. |
| [ui/.oxfmtrc.json](../ui/.oxfmtrc.json) | Formatter settings: 100-column lines, single quotes, semicolons. |

| npm script | Action |
| --- | --- |
| `dev` | Serves the view at `http://localhost:5173` and updates the page as files change. |
| `check` | Type-checks every package and the Vite configuration without emitting files. |
| `lint` | Lints `ui/` with oxlint, denying warnings and reporting unused suppressions. |
| `format` | Rewrites the files in `ui/` with oxfmt. |
| `format:check` | Reports files that oxfmt would change, without writing. |
| `build` | Bundles the view into `ui/dist/` with Vite. |
| `test` | Runs the view's tests once with Vitest. They cover only the data layers, the decoders in `@dageist/host` and the functions that prepare data for display, against the fixtures written from Rust, with expectations written by hand; React components are not tested. |

Runtime dependencies, bundled into `ui/dist/` and pinned to exact versions in
the package that uses them: React 19.3.1 (`react`, `react-dom`),
[dnd kit](https://dndkit.com) 0.5.3 (`@dnd-kit/react`, `@dnd-kit/dom`) for drag
and drop, and [flechette](https://github.com/uwdata/flechette) 2.7.1, used by
`@dageist/host`, for reading the Arrow stream of a block. Development dependencies, pinned in
[ui/package.json](../ui/package.json), are Vite with its React plugin, Tailwind
CSS with its Vite plugin, React's type declarations, TypeScript, the oxlint linter
with its type-aware companion `oxlint-tsgolint`, the oxfmt formatter,
Vitest 4.1.12 for the tests of the data layers, and Node's type declarations
(`@types/node`) for the Vite configuration.

The Vite and Vitest configurations are TypeScript that runs in Node. They are
type-checked against `@types/node` through
[ui/tsconfig.node.json](../ui/tsconfig.node.json) and linted with the Node rules
in [ui/.oxlintrc.json](../ui/.oxlintrc.json).
