# Build And Launch The Application

The host starts an engine worker. A development build starts a separate
executable, and a release build starts itself. The two builds differ in the
commands below. The functions `development_worker` and `measure_worker` in
[startup.rs](../../../../crates/dageist-tauri/src/startup.rs) implement the
choice that this page describes.

## Build For Development

Build the view and the separate worker from the repository root. Then run the
host with its default features.

```sh
npm --prefix ui run build
cargo build --offline --locked --profile measure -p dageist-polars --bin dageist-polars-engine
cargo run --offline --locked -p dageist-tauri
```

Append `-- bridge` to the last command to serve the same application to a
browser. The [view skill](../../dageist-view/SKILL.md) says how to work on the
view with the bridge and the development server.

### How The Host Finds The Worker

The host takes the absolute path in `DAGEIST_POLARS_ENGINE` when that variable
is set. A relative path is refused, and the host says so. Without the variable,
the host looks for `dageist-polars-engine` in the `measure` folder beside the
folder of its own Cargo profile. With the default target folder, this path is
`target/measure/dageist-polars-engine`. The host adds the suffix of the
platform's executables to the name.

- Build the host and the worker in the same target folder. Set
  `CARGO_TARGET_DIR` for both commands, or for neither.
- A host that is built with `--target` finds a worker that is built with the
  same `--target`.
- A host that is moved out of its target folder looks beside its new place and
  finds no worker. Set `DAGEIST_POLARS_ENGINE` for it.
- If the path of the host has fewer than two folders above it, the host has
  no place to look and says so.

### Diagnose A Panic Of The Worker

The `measure` worker is optimised and has no debug assertions or overflow
checks. To diagnose a panic with them, build the standalone worker in the
default profile:

```sh
cargo build --offline --locked -p dageist-polars --bin dageist-polars-engine
```

Set `DAGEIST_POLARS_ENGINE` to the absolute path of this worker when you start
the host. The client captures the panic message of the worker on its standard
error.

## Build For Release

Build the view and one application executable:

```sh
npm --prefix ui run build
cargo build --release --offline --locked -p dageist-tauri --features embedded-polars
```

Run `target/release/dageist`, or `target/release/dageist bridge` for the browser.
The application starts the same executable as `dageist engine polars` over
private pipes. This build is independent of a separate worker executable and of
the `DAGEIST_POLARS_ENGINE` setting.
