# Run A Document

A run walks the steps of a step document, builds each accepted step in Polars, and reports what each
step gives. The editor decides what may be built. The engine builds it and observes the result.
This reference gives the transaction between them. The code is in
[run.rs](../../../../crates/dageist-editor/src/document/run.rs) of the editor,
[execution.rs](../../../../crates/dageist-engine-contract/src/execution.rs) of the contract and
[execution.rs](../../../../crates/dageist-polars/src/execution.rs) of the adapter.

## The Transaction

`DocumentRuns::execute_document` runs one transaction. A caller gives the request, the connected
inputs, the mode, the ordered step identifiers and a gate. On the wire, a transaction has one request
identifier, one deadline and one final answer. The worker side is in
[document.rs](../../../../crates/dageist-polars/src/engine_worker/document.rs).

The mode sets the source and the result:

| Mode | Source | Result |
| --- | --- | --- |
| `SchemaResolution` | A lazy frame | The schema after each step, with a cooperative stop between steps |
| `Counted` | Held working rows | The schema after each step, then the rows that each accepted step kept |
| `Preview` | Held working rows | The rows after the steps of a prefix, up to a limit |

A cooperative stop discards the transaction and gives no result. A cancelled request or an expired
deadline gives an engine error.

## The Turn

Before each step, the engine asks the gate to decide a `WalkTurn`. The turn holds the index and
identifier of the step, the continuation ordinal and the input schema. The input schema is the schema
of the source for the first step. For a later step it is the output schema that the engine accepted
for the step before. The turn also holds the typed facts of the connected inputs and a context for the
pure questions of the walk. Each pure question travels as its own `Ask` request.

The gate answers in one of two ways:

- `Allow` carries an `AllowedStep`. It holds the index, identifier and ordinal of the step and its
  initial call. It also holds the grouping methods in document order and a flag that says the walk
  left part of the step unjudged.
- `Stop` ends the transaction. The editor keeps the refusal or the incomplete step as its diagnostic.

A step with a hole is incomplete. The editor reports an incomplete step before a refusal at the same
step. The engine rejects an answer that does not match the turn.

## What The Engine Builds

The engine checks the arguments of an allowed step against the catalogue again. It then builds the
step method by method. A rule that depends on the actual receiver and
argument dtypes is applied here, because only the engine holds them. A call travels as a catalogue
entry identifier with tagged arguments and lossless scalar encodings.

The engine resolves the schema after the step with `collect_schema`, and the dtype after each method
of each expression. It reports the output schema, the columns that the step added or replaced, the
resolved dtypes of each expression and any refusal with its location. A refusal by Polars stops the
transaction at that step. A step that needs a collect collects while it is built.

## Counted Runs And Previews

A counted run first resolves the schema of every step. It then runs each accepted step once on the
held working rows. For each step it records the rows received, the rows kept and the first values of
the columns that the step changed. If the collection of a step fails, the step reports the failure.
Each later step reports that it was not reached.

A preview resolves the schema of the prefix, limits the result of its last step to the rows asked
for and collects it. The working rows hold up to 10,000 rows (`WORKING_ROWS` in
[preparations.rs](../../../../src/preparations.rs)). A preview shows up to 1,000 rows
(`MAX_PREVIEW_ROWS` in [node.rs](../../../../crates/dageist-tauri/src/node.rs)).

## The Report

The editor assembles the report from its walks and the observations of the engine. Each step has one
outcome:

- `Valid`, with the output schema and the changed columns.
- `Refused`, with the refusal and its location.
- `Incomplete`, with the location of the hole.
- `NotRun`, with the identifier of the first step that stopped the run.

The report holds an output frame when every step is valid, and the output of an empty document is
its source. A run that stops early omits the output. The host turns the report into the view that
the step editor shows.
