---
name: dageist-engine
description: Work on the boundary between the dageist application and the Polars engine. The work includes the engine contract and its wire, the client, the worker process, the run of a document, engine failures and restart, and the tests and measurements at this boundary. Use when you change the contract, the client, the worker or their tests, or when you measure the boundary.
---

# Dageist Engine

The repository guide lists the packages of the boundary, the limits and the commands of their
checks. The modules of the contract, the client and the worker hold their own contracts in their
doc comments. The references below hold what no single file states:

- [engine-boundary.md](references/engine-boundary.md): which package owns each part of the
  boundary, what a change rebuilds, and where each fact is.
- [run-a-document.md](references/run-a-document.md): the transaction between the editor and the
  engine for a step document.
- [failures-and-restart.md](references/failures-and-restart.md): the kinds of an engine failure
  across the layers, and which of them ask again.
- [check-the-worker.md](references/check-the-worker.md): what each check of the worker covers.
- [where-the-tests-run.md](references/where-the-tests-run.md): which package holds which kind of
  test.
- [measure-the-boundary.md](references/measure-the-boundary.md): how to time an edit, count its
  calls and time a rebuild.

## Put A Change At Its Owner

- A type that both sides share belongs in the contract. A rule that needs only entries and arguments
  belongs in the catalogue. A rule that needs the dtypes of the actual receiver and arguments
  belongs in the builders of the adapter. [The boundary reference](references/engine-boundary.md)
  gives each owner.
- [What a change rebuilds](references/engine-boundary.md#what-a-change-rebuilds) says which changes
  need a new worker, among them a change to what the compatibility digest covers.

## Decide On The Kind Of A Failure

- Read the kind of an `EngineError` and never its message.
  [The failure reference](references/failures-and-restart.md#the-kinds-across-the-layers) says which
  layer concludes each kind and which kinds ask again.
- A limit refuses one request and leaves the worker running. Add a new limit to `Limit` in
  [limits.rs](../../../crates/dageist-engine-contract/src/limits.rs). The worker checks it when it
  admits a request.

## Test At The Right Package

- [Where the tests run](references/where-the-tests-run.md#the-rule-for-a-new-test) gives the package
  of a new test.
- [Check the worker](references/check-the-worker.md) says what each check covers and how to run it.
