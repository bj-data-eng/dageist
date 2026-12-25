# Host Snapshots

This page lists the snapshot tests of the host and the fixture files that they write in `ui/packages/host/fixtures/`.

> Written by `snapshot::tests::the_reference_page_is_what_the_registry_holds` of `dageist-tauri` from the registry in [`snapshot.rs`](../../crates/dageist-tauri/src/snapshot.rs). Do not edit.
>
> Refresh command: `DAGEIST_REFRESH_HOST_SNAPSHOTS_REFERENCE=1 cargo test --offline --locked -p dageist-tauri snapshot::tests::the_reference_page_is_what_the_registry_holds`

## Snapshot Tests

Each test compares the values in its committed files with what the host returns. If a value differs, the test fails, and the message gives the refresh command.

The column "Snapshot" gives the module of each test. The other tables use this short name in place of the full path of the test.

| Snapshot | Test | Refresh variable | Files | Fails after a change to |
| --- | --- | --- | --- | --- |
| `catalogue` | [`catalogue::tests::the_snapshot_is_what_the_command_returns`](../../crates/dageist-tauri/src/catalogue.rs) | `DAGEIST_REFRESH_CATALOGUE` | 1 | the catalogue, its language file or its view |
| `corpus` | [`corpus::tests::the_snapshot_is_what_the_host_reports`](../../crates/dageist-tauri/src/corpus/tests.rs) | `DAGEIST_REFRESH_CORPUS` | 5 | the catalogue, the tables of allowed combinations, a part that an edit of the engine adds to a document, the walk or a report |
| `document` | [`document::tests::the_snapshots_are_what_the_commands_return`](../../crates/dageist-tauri/src/document/tests.rs) | `DAGEIST_REFRESH_EDITS` | 2 | the edits of the engine, their requests, or the views of a document and of the answer of `edit_document` |
| `gallery` | [`gallery::tests::the_snapshot_is_what_the_host_reports_of_each_example`](../../crates/dageist-tauri/src/gallery.rs) | `DAGEIST_REFRESH_GALLERY` | 1 | an example in `samples/gallery`, the view of a document, or how a step of an example ends |
| `graph` | [`graph::tests::the_snapshot_is_what_the_command_returns`](../../crates/dageist-tauri/src/graph/tests.rs) | `DAGEIST_REFRESH_GRAPH` | 1 | the timing corpus, working a graph out or the graph view |
| `memory` | [`memory::tests::the_snapshot_is_what_the_host_reports`](../../crates/dageist-tauri/src/memory.rs) | `DAGEIST_REFRESH_MEMORY` | 1 | what the host writes of the memory of the machine and of the engine worker, the string of a size, or the command `engine_memory` |
| `node` | [`node::tests::the_snapshots_are_what_the_commands_return`](../../crates/dageist-tauri/src/node/tests.rs) | `DAGEIST_REFRESH_STEP_REPORTS` | 8 | the timing corpus, the step document or its run, the walk of the tables, the laziness of the catalogue, or the views of what they report |
| `offers` | [`offers::tests::the_snapshots_are_what_the_commands_return`](../../crates/dageist-tauri/src/offers/tests.rs) | `DAGEIST_REFRESH_OFFERS` | 19 | the tables of allowed combinations, the rules, the offers or their views |
| `report::census` | [`report::census::tests::the_snapshot_is_what_the_host_reports`](../../crates/dageist-tauri/src/report/census/tests.rs) | `DAGEIST_REFRESH_CENSUS` | 1 | a variant that the step editor has to handle, such as a kind of `root`, a kind of parameter, a class of dtype, a cause or rule of a refusal, a state of a step or of its rows, or a kind of input |
| `sample_table` | [`sample_table::tests::the_snapshots_are_what_the_commands_return`](../../crates/dageist-tauri/src/sample_table/tests.rs) | `DAGEIST_REFRESH_TABLE_SNAPSHOTS` | 4 | the views of an opened table or the frame of a block |

## Fixture Files

The tests of the view decode these files.

| File | Snapshot | Holds |
| --- | --- | --- |
| [`catalogue.json`](../../ui/packages/host/fixtures/catalogue.json) | `catalogue` | The view of the catalogue that `operation_catalogue` returns, with the words of the language file. |
| [`census.json`](../../ui/packages/host/fixtures/census.json) | `report::census` | Every variant that the step editor has to handle, listed from the Rust types. |
| [`corpus-methods.json`](../../ui/packages/host/fixtures/corpus-methods.json) | `corpus` | Each method after a value of each result length that the engine allows before it. The file also holds one method in each context. |
| [`corpus-parameters.json`](../../ui/packages/host/fixtures/corpus-parameters.json) | `corpus` | Each entry with every parameter that the engine offers and that no other document gives it. |
| [`corpus-refused.json`](../../ui/packages/host/fixtures/corpus-refused.json) | `corpus` | A refusal for each cause, and for each stage of Polars that refuses a call in the tables. The file also holds one for each rule that the tables give a call or that the walk applies. |
| [`corpus-roots.json`](../../ui/packages/host/fixtures/corpus-roots.json) | `corpus` | Each root of an expression: a column, a connected value or list, a literal, a hole and each function. The file also holds the conditions and one in each context. |
| [`corpus-steps.json`](../../ui/packages/host/fixtures/corpus-steps.json) | `corpus` | Each step of the catalogue as it is added, and with each parameter that the engine offers. |
| [`edit-edited.json`](../../ui/packages/host/fixtures/edit-edited.json) | `document` | The answer of `edit_document` to an edit that the engine made. |
| [`edit-refused.json`](../../ui/packages/host/fixtures/edit-refused.json) | `document` | The answer of `edit_document` to a list of two edits. The engine refuses the second one. |
| [`fits-argument.json`](../../ui/packages/host/fixtures/fits-argument.json) | `offers` | What `candidate_fits` returns for columns and an input as the argument `by` of `Expr.dt.offset_by`. |
| [`fits-root.json`](../../ui/packages/host/fixtures/fits-root.json) | `offers` | What `candidate_fits` returns for three columns and two inputs, one of them a list, as the root of an expression in `filter`. |
| [`gallery.json`](../../ui/packages/host/fixtures/gallery.json) | `gallery` | The document of each transform of the gallery workspace in `samples/gallery`, and how each of its steps ends. The gallery page of the view draws these examples. |
| [`graph.json`](../../ui/packages/host/fixtures/graph.json) | `graph` | The graph view of the timing corpus in `crates/dageist-test-support/corpus/timing`, as the command `graph` returns it. The test writes the folder of each file as `/sample`, so the snapshot is the same on each machine. |
| [`literal-boolean.json`](../../ui/packages/host/fixtures/literal-boolean.json) | `offers` | What `read_literal` reads from `True`. In a parameter that takes an integer, a float or a string, the result is a Boolean and a string. |
| [`literal-date.json`](../../ui/packages/host/fixtures/literal-date.json) | `offers` | What `read_literal` reads from `10-03-2026` as a `Date` value. |
| [`literal-expression.json`](../../ui/packages/host/fixtures/literal-expression.json) | `offers` | What `read_literal` reads from `1.5` as the argument `by` of `Expr.dt.offset_by`. |
| [`literal-integer.json`](../../ui/packages/host/fixtures/literal-integer.json) | `offers` | What `read_literal` reads from `12` as an integer value. |
| [`literal-list-unread.json`](../../ui/packages/host/fixtures/literal-list-unread.json) | `offers` | What `read_literal` answers for `[1, "a"]`, with the words that say why it cannot read the list. Python finds no common dtype for the items. |
| [`literal-list.json`](../../ui/packages/host/fixtures/literal-list.json) | `offers` | What `read_literal` reads from `[1, 2]` as the argument `other` of `Expr.is_in`, with what the tables say of it there. |
| [`literal-root-and-argument.json`](../../ui/packages/host/fixtures/literal-root-and-argument.json) | `offers` | What `read_literal` reads from `1.5` as a root in `filter` and as the argument `n` of `Expr.shift`. |
| [`literal-sample-values.json`](../../ui/packages/host/fixtures/literal-sample-values.json) | `offers` | What `read_literal` reads from each numeric and string literal that the starting steps of the editor hold. |
| [`literal-unread.json`](../../ui/packages/host/fixtures/literal-unread.json) | `offers` | What `read_literal` answers for `1x` as a `Duration`, which it cannot read. |
| [`memory.json`](../../ui/packages/host/fixtures/memory.json) | `memory` | The views of the memory of the machine and of the engine worker. The test builds their readings by hand, so the file is the same wherever it is written. |
| [`node-document.json`](../../ui/packages/host/fixtures/node-document.json) | `node` | What `node_document` returns: the steps of the timing corpus as the host holds them, with the report of their run. |
| [`node-inputs.json`](../../ui/packages/host/fixtures/node-inputs.json) | `node` | What `node_inputs` returns for the transform of the timing corpus. |
| [`offers-condition.json`](../../ui/packages/host/fixtures/offers-condition.json) | `offers` | What `offers_at` returns in `select` after the `then` of a condition. |
| [`offers-grid.json`](../../ui/packages/host/fixtures/offers-grid.json) | `offers` | Every call in every context, after every state of the expression so far. The view's grid test runs it through the functions of the editor to find what they cannot express. |
| [`offers-root.json`](../../ui/packages/host/fixtures/offers-root.json) | `offers` | What `offers_at` returns at the root of an expression in `select`. |
| [`offers-value.json`](../../ui/packages/host/fixtures/offers-value.json) | `offers` | What `offers_at` returns in `select` after an expression that gives one `Datetime` value per row. |
| [`options.json`](../../ui/packages/host/fixtures/options.json) | `offers` | What `option_offers` returns for the parameter `how` of `LazyFrame.join` with `cross` picked. |
| [`step-entries.json`](../../ui/packages/host/fixtures/step-entries.json) | `offers` | What `step_entries` returns for a node with five columns and two connected tables. These are the steps that can be added. |
| [`step-report-incomplete.json`](../../ui/packages/host/fixtures/step-report-incomplete.json) | `node` | The report of a document whose second step holds a part still to pick. The third waits for that part. |
| [`step-report-refused.json`](../../ui/packages/host/fixtures/step-report-refused.json) | `node` | The report of a document whose second step the tables refuse, with the words of Polars that they record. The third does not run. |
| [`step-report-variants.json`](../../ui/packages/host/fixtures/step-report-variants.json) | `node` | A report that the host builds by hand, with the variants that no real document gives together. |
| [`step-report.json`](../../ui/packages/host/fixtures/step-report.json) | `node` | The report of a run of the steps of the timing corpus. |
| [`step-rows.json`](../../ui/packages/host/fixtures/step-rows.json) | `node` | What `rows_after_step` returns: the rows after the step `days_open`. |
| [`table-block-result.json`](../../ui/packages/host/fixtures/table-block-result.json) | `sample_table` | A block of the stored result as its frame in hexadecimal, at a fixed build time. |
| [`table-block-working-window.json`](../../ui/packages/host/fixtures/table-block-working-window.json) | `sample_table` | A block of the working window as its frame in hexadecimal, at a fixed build time. |
| [`table-result.json`](../../ui/packages/host/fixtures/table-result.json) | `sample_table` | The view of a stored result, at a fixed open time. |
| [`table-working-window.json`](../../ui/packages/host/fixtures/table-working-window.json) | `sample_table` | The view of an opened working window, at a fixed open time. |
| [`vocabulary.json`](../../ui/packages/host/fixtures/vocabulary.json) | `node` | The words of each closed list in a report, an edit and the catalogue, from the lists of variants of the engine. |
| [`wraps-root.json`](../../ui/packages/host/fixtures/wraps-root.json) | `offers` | What `wraps_at` returns in `select` for an expression that has no value yet. |
| [`wraps-value.json`](../../ui/packages/host/fixtures/wraps-value.json) | `offers` | What `wraps_at` returns in `select` after an expression that gives one `Int64` value per row. These are the functions that can take it in a parameter. |

## Refresh A Snapshot

To refresh the files of a test, do these steps:

1. Run the refresh command of the test.
2. Run the commands in the column "Then", in the given order.
3. Examine the diff. If the decoders refuse a changed file, change the contract and the decoders in `ui/packages/host/src/` to agree with the host.

Do not edit a fixture file by hand.

| Snapshot | Refresh command | Then |
| --- | --- | --- |
| `catalogue` | `DAGEIST_REFRESH_CATALOGUE=1 cargo test --offline --locked -p dageist-tauri catalogue::tests::the_snapshot_is_what_the_command_returns` | `npm --prefix ui run format`<br>`npm --prefix ui run test` |
| `corpus` | `DAGEIST_REFRESH_CORPUS=1 cargo test --offline --locked -p dageist-tauri corpus::tests::the_snapshot_is_what_the_host_reports` | `npm --prefix ui run test` |
| `document` | `DAGEIST_REFRESH_EDITS=1 cargo test --offline --locked -p dageist-tauri document::tests::the_snapshots_are_what_the_commands_return` | `npm --prefix ui run format`<br>`npm --prefix ui run test` |
| `gallery` | `DAGEIST_REFRESH_GALLERY=1 cargo test --offline --locked -p dageist-tauri gallery::tests::the_snapshot_is_what_the_host_reports_of_each_example` | `npm --prefix ui run test` |
| `graph` | `DAGEIST_REFRESH_GRAPH=1 cargo test --offline --locked -p dageist-tauri graph::tests::the_snapshot_is_what_the_command_returns` | `npm --prefix ui run format`<br>`npm --prefix ui run test` |
| `memory` | `DAGEIST_REFRESH_MEMORY=1 cargo test --offline --locked -p dageist-tauri memory::tests::the_snapshot_is_what_the_host_reports` | `npm --prefix ui run format`<br>`npm --prefix ui run test` |
| `node` | `DAGEIST_REFRESH_STEP_REPORTS=1 cargo test --offline --locked -p dageist-tauri node::tests::the_snapshots_are_what_the_commands_return` | `npm --prefix ui run format`<br>`npm --prefix ui run test` |
| `offers` | `DAGEIST_REFRESH_OFFERS=1 cargo test --offline --locked -p dageist-tauri offers::tests::the_snapshots_are_what_the_commands_return` | `npm --prefix ui run format`<br>`npm --prefix ui run test` |
| `report::census` | `DAGEIST_REFRESH_CENSUS=1 cargo test --offline --locked -p dageist-tauri report::census::tests::the_snapshot_is_what_the_host_reports` | `npm --prefix ui run format`<br>`npm --prefix ui run test` |
| `sample_table` | `DAGEIST_REFRESH_TABLE_SNAPSHOTS=1 cargo test --offline --locked -p dageist-tauri sample_table::tests::the_snapshots_are_what_the_commands_return` | `npm --prefix ui run format`<br>`npm --prefix ui run test` |

The files of `corpus` have one document on each line. The view's formatter ignores them, because [`ui/.oxfmtrc.json`](../../ui/.oxfmtrc.json) lists them.

The files of `gallery` have one document on each line. The view's formatter ignores them, because [`ui/.oxfmtrc.json`](../../ui/.oxfmtrc.json) lists them.

## Requests Of The View

The file [`requests.json`](../../ui/packages/host/fixtures/requests.json) goes the other way. The view test [`requests.test.ts`](../../ui/packages/host/src/requests.test.ts) writes it, and tests of the host read it. The file holds each command that the view sends, with every kind of request in [`contract.ts`](../../ui/packages/host/src/contract.ts).

The view test compares the file with what the two transports of the view send. If they differ, the view test fails. These tests of the host fail when the host does not serve a command in the file or cannot read its arguments:

- [`bridge::tests::the_bridge_reads_each_request_the_view_sends`](../../crates/dageist-tauri/src/bridge/tests.rs)
- [`commands::tests::the_view_sends_every_command_the_application_registers_and_no_other`](../../crates/dageist-tauri/src/commands/tests.rs)
- [`commands::tests::each_command_reads_each_argument_the_view_sends_it`](../../crates/dageist-tauri/src/commands/tests.rs)
- [`commands::tests::each_window_command_serves_the_requests_the_view_sends`](../../crates/dageist-tauri/src/commands/tests.rs)

After a change to a request in the view, do these steps:

1. Run `npm --prefix ui run test -- packages/host/src/requests.test.ts --update`.
2. Examine the diff.
3. Run the tests of the host.

If a test of the host fails, the two sides differ. Change the side that is wrong: the command or its request in `crates/dageist-tauri/src/`, or the view in `ui/packages/host/src/`. After a change to the view, do the steps again.

## View Tests That Follow

After a refresh, these tests can fail until the view follows the change.

| Snapshot | View test | Fails when | Until |
| --- | --- | --- | --- |
| `corpus` | [`corpus.test.ts`](../../ui/packages/steps/src/model/corpus.test.ts) | the corpus gets a document with a part that the editor cannot build | the editor draws the part, or `ui/packages/steps/src/model/limits.ts` declares it as a gap with its reason |
| `gallery` | [`gallery.test.ts`](../../ui/packages/steps/src/model/gallery.test.ts) | a part has no example left, an example that the test names is gone or does not draw the parts that the test expects of it, two examples have one name, an example stands in no group, the examples that do not run stand in other groups than `Waiting parts` and `Refusals and failures` or in only one of them, or an example of `Refusals and failures` runs | an example draws each part of `ui/packages/steps/src/model/parts.ts`, the test names examples that exist and expects the parts they draw, each example has a name of its own and a group, and the two groups for examples that do not run hold them |
| `node` | [`vocabulary.test.ts`](../../ui/packages/host/src/vocabulary.test.ts) | the engine adds a variant to a closed list in `vocabulary.json` | the contract and the decoders in `ui/packages/host/src/` name the variant |
| `offers` | [`grid.test.ts`](../../ui/packages/steps/src/model/grid.test.ts) | `offers-grid.json` changes | the declared gaps in `ui/packages/steps/src/model/limits.ts` follow the change, or the editor draws what the engine allows |
| `report::census` | [`census.test.ts`](../../ui/packages/steps/src/model/census.test.ts) | the census gets a variant that the editor does not draw | the editor draws the variant, or `ui/packages/steps/src/model/limits.ts` declares it as a gap with its reason |
