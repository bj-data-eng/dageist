# Check The Worker

The worker is the process that runs Polars for the application. Its entry is described in
[engine_worker/mod.rs](../../../../crates/dageist-polars/src/engine_worker/mod.rs). This reference
says what each check of the worker covers. The commands are in the
[command inventory](../../../../AGENTS.md#command-inventory). Run each command with
`pisct run --timeout-seconds N --` and a limit that suits the build.

## What Each Check Covers

| Check | Covers |
| --- | --- |
| `-p dageist-polars --lib engine_worker::` | The unit tests of the worker: negotiation, request admission, deadlines, replies and shutdown |
| `-p dageist-polars --test worker_questions` | The standalone worker against the in-process engine: questions, frames, previews, connected inputs, table reads, metadata, Arrow blocks and sample generation |
| `-p dageist-polars --test worker_panics` | The calls that panic Polars because of a size or a count: each is refused with a typed failure and the worker goes on answering |
| `-p dageist-polars --test worker_memory` | A worker with a memory threshold stops when a request passes it, and the client reports that it ran out of memory |
| `-p dageist-polars --test worker_readings` | The readings of memory describe the worker that they are taken of |
| `-p dageist-polars --test engine_settings` | The settings of the host reach the Polars that the worker runs |
| `-p dageist-tauri --test worker_dispatch` | The host dispatches the worker mode before the CLI, Tauri and the workspace start. Run it with the default features and with `embedded-polars`. |
| `-p dageist-tauri --features embedded-polars --test real_worker` | The host serves the sample workspace through the worker that it starts for itself |
| `-p dageist-engine-client --test controlled_worker` | The client against a controlled worker that is not Polars: start and replacement, frames, tables, documents, memory readings, panics and the cache of pure answers |

Cargo gives each integration test of the adapter the path of the standalone worker. The tests use
the client to negotiate with the worker and compare its answers with the in-process engine. The host
tests that start a worker need the built view, because the host embeds `ui/dist/`.

## The Controlled Worker

The controlled worker answers from the fixtures in `tests/support` of the client. It lets the tests
force a fault that Polars would not give: a malformed frame, a hang, an abort or a late reply.

To run the fixed-seed campaign of bad worker output and process retirement, run the target with the
filter `protocol_fuzz::`:

```sh
pisct run --timeout-seconds 600 -- cargo test --offline --locked \
  -p dageist-engine-client --test controlled_worker -- protocol_fuzz::
```

The same target holds every other transport test of the client. List the tests with `-- --list` and
run one by its name. Some tests wait for a worker to close on idle, or for a reading to age. These
tests are ignored. Run them with `-- --ignored`.

## A Debug Worker

The `measure` profile builds Polars as its release runs, with line tables and with no debug
assertions or overflow checks. To diagnose a panic with both on, build the standalone worker in the
default profile:

```sh
pisct run --timeout-seconds 3600 -- cargo build --offline --locked \
  -p dageist-polars --bin dageist-polars-engine
```

With Cargo's default target directory, the worker is `target/debug/dageist-polars-engine`. With
`CARGO_TARGET_DIR`, look for `debug/dageist-polars-engine` under that directory. Give the absolute
path of the worker to a host that runs without `embedded-polars` through `DAGEIST_POLARS_ENGINE`.
[How the host finds the worker](../../dageist-host/references/build-and-launch.md#how-the-host-finds-the-worker)
gives the rule. The client captures the panic message that the worker writes to its standard error.
