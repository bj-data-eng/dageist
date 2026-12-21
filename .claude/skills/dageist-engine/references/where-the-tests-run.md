# Where The Tests Run

A test belongs to the package that owns the behavior that it checks. The lowest package that holds
the behavior gets the test. Polars enters a test only where the test needs it. This reference says
which package holds which kind of test. [AGENTS.md](../../../../AGENTS.md#command-inventory) gives
the command of each package.

## The Rule For A New Test

1. If the test needs Dageist values, put it in the lowest package that owns the behavior. The
   contract, catalogue, editor, text and client suites build without Polars.
2. If the test builds a call in Polars, put it in the adapter. The same holds for a scan, a stored
   table, a sample or a block.
3. If the test compares dageist with Polars, put it in the harness. Polars is the evidence there.
4. If more than one package needs a fixture, put it in
   [`dageist-test-support`](../../../../crates/dageist-test-support/src/lib.rs). No package includes
   the test file of another package.
5. If the test needs the engine and a core or host path, give the engine to the code through the
   interface. The tests of the core and the host take the adapter in this way.

## Which Package Holds What

| Package | Holds | Location |
| --- | --- | --- |
| `dageist-engine-contract` | The model and the wire: dtype spellings, scalars, time zone parsing, frames, transfers, the turns of a document and the wire fuzz target | [tests/](../../../../crates/dageist-engine-contract/tests/) and the modules |
| `dageist-catalog` | Entry metadata, defaults, parameter roles, argument errors, the parsing and the coverage of the tables, and the inventory against Python | [src/tests/](../../../../crates/dageist-catalog/src/tests/mod.rs), [tests/](../../../../crates/dageist-catalog/tests/) |
| `dageist-editor` | The step document, its edits, the walk, the offers and the words, with neutral schemas and scripted replies to questions | [tests/document/](../../../../crates/dageist-editor/tests/document/main.rs), [src/catalog/tests/](../../../../crates/dageist-editor/src/catalog/tests/language.rs) |
| `dageist-text` | Names, syntax, spans and the round trips of authored text | [tests/](../../../../crates/dageist-text/tests/) |
| `dageist-engine-client` | Frames, client state, transport, deadlines and restart, against a controlled worker that is not Polars | [tests/controlled_worker/](../../../../crates/dageist-engine-client/tests/controlled_worker/main.rs) |
| `dageist-polars` | The builders and their census, the answers to queries, the allocator, the start-up, scans, stored tables, samples, blocks and the worker | [src/catalog/tests/](../../../../crates/dageist-polars/src/catalog/tests/mod.rs), [tests/](../../../../crates/dageist-polars/tests/) |
| `dageist-polars-fuzz` | The independent comparison with Polars: grids, tables, campaigns, document runs, editor questions and the text round trip | [tests/](../../../../crates/dageist-polars/fuzz/tests/) |
| `dageist` | The behavior of the graph and the workspace, revisions, layout and the totals of the orders sample | [tests/](../../../../tests/session.rs) |
| `dageist-tauri` | Commands, the bridge, serialized reports, the state after an engine stops, limits, previews, rows and the host snapshots | the `tests.rs` files under [src/](../../../../crates/dageist-tauri/src/main.rs) and [tests/](../../../../crates/dageist-tauri/tests/real_worker.rs) |
| `api/generator` | Package discovery, the public API inventories, the pinned build and features, and the Python inventory | its own workspace |

The harness holds the grids, the tables and the campaigns as
[the fuzz skill](../../dageist-fuzz/SKILL.md) describes. The builder census belongs to the adapter.
The comparison with released Python Polars belongs to the harness, as
[the polars skill](../../dageist-polars/references/check-builder-results.md) describes.

## What Each Layer Is Given

Editor and catalogue tests construct schemas, fields, scalars and input descriptions. They use fixed
replies to questions where the test checks the consumer of a reply. The tests of the adapter make
tables through the engine interface from fixture data, scans or stored tables. Core and host tests
take the adapter through the interface, and the host commands of production use the engine client.

The tests of the adapter, the harness, the editor and the host share the timing corpus. Its module
doc in [`dageist-test-support`](../../../../crates/dageist-test-support/src/corpus.rs) says what it
holds.

The host checks the state that a person sees when an engine stops. The real worker runs in the
integration targets `worker_dispatch` and `real_worker` of the host and in `worker_questions` of
the adapter. [Check the worker](check-the-worker.md) lists them.
