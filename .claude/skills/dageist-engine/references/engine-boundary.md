# The Engine Boundary

The engine boundary separates the application side from Polars. Polars lives in the adapter, and the
worker process runs the adapter. The
[application side](../../dageist-polars/references/build-profiles.md#the-application-side) is every
package that has no Polars in its dependency tree. This reference says which package owns each part of the boundary, which changes rebuild Polars, and
where each fact about the boundary is held.

## Who Owns What

| Part | Package | Owns |
| --- | --- | --- |
| Host | `dageist-tauri` | The window, the dialogs and the IPC commands. It starts the worker and chooses its settings. |
| Core | `dageist` | The graph, the workspace, the revisions and the document reports. It works the graph out through the engine interface. |
| Editor | `dageist-editor` | The step document and its edits. It walks each step and decides what the engine may build. |
| Catalogue | `dageist-catalog` | The entries, the validation of each argument and the measured rules. |
| Contract | `dageist-engine-contract` | The dtypes, scalars, handles, errors, limits, operations and the wire that both sides share. |
| Client | `dageist-engine-client` | The supervision of the worker process and the engine interface served over its pipes. |
| Adapter | `dageist-polars` | The builders, the execution of admitted calls, the scans, the stored tables, the samples, the previews, the blocks and the worker. |
| Harness | `dageist-polars-fuzz` | The independent Polars oracle, the grids and the campaigns. |

[The packages page](../../../../docs/reference/packages.md) lists each dependency between these
packages.

## How The Sides Connect

The core and the host call the engine through the synchronous traits of the contract, such as
`Engine`, `GraphEngine` and `DocumentRuns`. A caller names the engine and the request in an
`EngineContext`. The desktop and the bridge pass the `EngineClient`, which runs Polars in a child
process over local pipes. Tests and measurements can pass `InProcessEngine` of the adapter, which
offers the same traits in the calling process.

The editor does not call Polars. It walks each step of a document against the schema that the engine
reports, and it tells the engine which calls to build. The adapter builds those calls. It applies
the rules that need the dtypes of the actual receiver and arguments. [Run a document](run-a-document.md)
gives the transaction.

## What A Change Rebuilds

The adapter depends on the editor in its tests only. A change to the walk, the document, the offers
or the words of the editor will rebuild the editor and its users. The adapter and Polars will stay
as they are. The release host with `embedded-polars` links the adapter, so it will rebuild when the
adapter changes. The default host build starts a separate worker and links no Polars.

To check this property, build the worker. Change one source file of the editor. Build the worker
again. Cargo will report that the worker is up to date. The
[application-side check](../../../../api/check-application-side.py) lists the packages that hold
Polars in their dependency tree.

A change to what the compatibility digest covers will make the client refuse a worker that carries
the old digest. Build the worker again with the host after such a change.

## Where Each Fact Is

Each fact has one owner. Read the owner before you change the fact.

| Fact | Owner |
| --- | --- |
| Dtypes, schemas, scalars and their document spelling | [types.rs](../../../../crates/dageist-engine-contract/src/types.rs), [dtype.rs](../../../../crates/dageist-engine-contract/src/dtype.rs), [scalar.rs](../../../../crates/dageist-engine-contract/src/scalar.rs) and the wire form in [wire/scalars.rs](../../../../crates/dageist-engine-contract/src/wire/scalars.rs) |
| How a time zone is resolved | [timezone.rs](../../../../crates/dageist-engine-contract/src/timezone.rs) |
| The pure questions that the editor asks | [polars/interface.rs](../../../../crates/dageist-engine-contract/src/polars/interface.rs) |
| The capabilities of an engine | [engine.rs](../../../../crates/dageist-engine-contract/src/engine.rs) |
| The turns of a document transaction | [execution.rs](../../../../crates/dageist-engine-contract/src/execution.rs) and [run-a-document.md](run-a-document.md) |
| The kinds of an engine error and which of them ask again | [error.rs](../../../../crates/dageist-engine-contract/src/error.rs) and [failures-and-restart.md](failures-and-restart.md) |
| The limits of a request | [limits.rs](../../../../crates/dageist-engine-contract/src/limits.rs) |
| The framing of the wire, the handshake and the compatibility digest | [wire/mod.rs](../../../../crates/dageist-engine-contract/src/wire/mod.rs) |
| The settings of the worker, such as its memory stop | [settings.rs](../../../../crates/dageist-engine-contract/src/settings.rs) and [startup.rs](../../../../crates/dageist-tauri/src/startup.rs) |
| What the view shows of memory | [client](../../../../crates/dageist-engine-client/src/memory.rs), [contract](../../../../crates/dageist-engine-contract/src/memory.rs), [worker](../../../../crates/dageist-polars/src/engine_worker/memory.rs), [host](../../../../crates/dageist-tauri/src/memory.rs) and [view](../../../../ui/apps/desktop/src/MemoryStatus.tsx) |
| The entries and the builders | [the catalogue model](../../dageist-catalogue/references/the-catalogue.md) |
| The worker: its entries, its handshake, its modules | [engine_worker/mod.rs](../../../../crates/dageist-polars/src/engine_worker/mod.rs) |
| The retry of a graph walk | `once_more` in [walk.rs](../../../../src/walk.rs) |
| The cache of worked results | [worked_cache.rs](../../../../src/worked_cache.rs) |
| The check of a source file | [source_stamp.rs](../../../../src/source_stamp.rs) |
| The prepared working rows | [preparations.rs](../../../../src/preparations.rs) |
| The edit transaction of a document | [document.rs](../../../../crates/dageist-tauri/src/document.rs) |
| The selected table and its blocks | [sample_table.rs](../../../../crates/dageist-tauri/src/sample_table.rs) |
