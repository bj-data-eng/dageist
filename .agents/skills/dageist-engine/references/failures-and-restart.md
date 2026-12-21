# Engine Failures And Restart

A request to the engine can fail because of the request, because of Polars, or because the worker
process ended. The kind of the failure decides who asks again. This reference gives the kinds across
the layers. The kinds of `EngineError` are in
[error.rs](../../../../crates/dageist-engine-contract/src/error.rs), and the kinds that the view
reads are in [failure.rs](../../../../crates/dageist-tauri/src/failure.rs).

## The Kinds Across The Layers

A caller decides on the kind of an `EngineError`. It never reads the message or the failure type of
the client.

| Engine failure | Concluded by | The walk asks again | Host kind | The view |
| --- | --- | --- | --- | --- |
| The worker ended before it answered, or it failed to start in a way that another start can mend | The client | Yes, once | `engineStopped` | Offers Retry. The step editor asks again by itself. |
| The worker passed the memory that it stops at | The client | No | `engineOutOfMemory` | Offers Retry. A person asks again, because the same work takes the same memory. |
| Polars panicked at the question | The worker | No | `enginePanicked` | Shows the panic. The next request will meet a new worker. |
| The worker cannot be started | The client | No | `engineUnavailable` | Shows the failure. Asking again cannot help. |
| A handle names a worker that has ended | The client | Yes, once | `engineStopped` | As for a stopped worker |
| A request passed a limit of the engine | The worker | No | `limit` | Shows the limit. The worker goes on. |
| A request that the engine could not accept, a backend failure, a cancellation or a deadline | Either | No | `failed` | Shows the message |

`EngineError::is_worth_asking_again` tells the kinds that ask again from the others. The walk and
the fallbacks of the host use this one test. A worker never sends a kind that only the client
concludes, as the doc comment of `EngineError` says.

## Handles Of An Ended Worker

A handle names the epoch of the worker that issued it, and a request that uses the handle fails
when that worker has ended. The failure says which kind of handle it was: a frame, working rows, a
connected column or a table. A worker that ended by a failure gives a stopped engine. A worker that
retired in order, for example after it idled out, gives a stale handle. Both ask again, because the
next request will meet a new worker. The doc comment `Handles` of the
[client](../../../../crates/dageist-engine-client/src/lib.rs) says how a lease and its release
work, and [frames.rs](../../../../crates/dageist-engine-client/src/frames.rs) holds the code.

## Where The Retries Are

- The core retries a whole walk once, in `once_more` of
  [walk.rs](../../../../src/walk.rs). The retry keeps the request, so it shares the deadline of the
  first walk.
- Every command that works the whole graph out uses this retry. The host adds none of its own.
- The run of a document for an edit, a block read and a question are single engine requests. Each
  reports its failure.
- A report or preview read that finds its prepared input retired rebuilds the input through a walk.
  The fallbacks in [node.rs](../../../../crates/dageist-tauri/src/node.rs) and
  [document.rs](../../../../crates/dageist-tauri/src/document.rs) use `is_worth_asking_again`, so they
  skip a walk after an out-of-memory end or a panic.
- The view asks again by itself for the offers, fits and readings that failed with `engineStopped`
  or because the host did not answer. A failure of another engine kind waits for the person. The code
  is in [ask.ts](../../../../ui/packages/steps/src/ask.ts).

## After A Failure

The graph, the documents and their revisions live in the core, so a restart of the worker keeps them.
The supervisor will start a new worker for the next request. A failure to start is latched: each request
gets the failure until a retry is allowed. The `retry_engine` command in
[startup.rs](../../../../crates/dageist-tauri/src/startup.rs) asks the client to start again. The view
calls it when the person chooses Retry. An engine that does not come up within the deadline of the
command is reported as stopped.

The host keeps the selected table across a restart and opens it again in the new worker, as
[open_table.rs](../../../../crates/dageist-tauri/src/sample_table/open_table.rs) says. The cache of
worked results finds a result only in the engine generation that made it, so a restart starts the
cache again.
