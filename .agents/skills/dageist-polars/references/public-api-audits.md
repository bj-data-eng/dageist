# Check The Public API Audits

The files under `api/` record the public API of the core, of each library crate under `crates/`
and of three Polars crates. Each file has one line for each public item. The
[generator](../../../../api/generator/src/lib.rs) writes the files from rustdoc JSON. It uses the
nightly toolchain that the whole workspace uses.

## The audits

| Audit | Content |
| --- | --- |
| [api/public-api.txt](../../../../api/public-api.txt) | The core, `dageist`. |
| [api/crates/](../../../../api/crates/dageist-editor.txt) | Each `crates/dageist-*` crate that has a library. A crate with items that exist on Windows only has a second file, `<crate>.windows.txt`. |
| [api/polars/](../../../../api/polars/polars-plan.txt) | `polars`, `polars-lazy` and `polars-plan`. The crate `polars-plan` holds expressions and their functions, `polars-lazy` the lazy frame, and `polars` the preludes that re-export them. A file holds the version, the commit of `vendor/polars` and the features that a build of `dageist-tauri` resolves for the crate. |
| [api/polars/python.txt](../../../../api/polars/python.txt) | The Python API of the same release, traced through its binding to the Rust items that it reaches. |

The host is a binary, so its package has no library to audit. The generator reads the folders
`crates/dageist-*`, so the library of `dageist-polars-fuzz` is outside the audits.

## Check the audits

To list the audits, and to check each audit against the current source, run:

```sh
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --list
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --check
```

The check prints `current` and the path of each audit, and it exits successfully. If an audit is
stale or missing, the check fails with `stale API artifacts:` and the names of those audits. The
check writes no file. The option `--root`, `--polars` or `--crate <name>` limits either command to
the core, to the Polars audits or to one audit.

The Cargo offline mode needs each crate of [Cargo.lock](../../../../Cargo.lock) in the local
cache, including the crates for other platforms. If the check reports a crate that it cannot
download, run `cargo fetch --locked` once.

## The features of a Polars audit

A Polars audit lists the features that a build of `dageist-tauri` enables for its crate. These are
the features of a release build. They can be more than the list in
[crates/dageist-polars/Cargo.toml](../../../../crates/dageist-polars/Cargo.toml), because Polars'
crates turn features on for each other. The generator refuses to write a Polars audit if a build
of the crate on its own resolves other features than that build.

## The audit of the Python API

The file `api/polars/python.txt` covers `Expr` and its namespaces, `when` and `then`, `LazyFrame`,
`LazyGroupBy`, the functions of `polars.functions` and the `scan_*` functions. Its header says what
it leaves out, such as the eager `DataFrame` and `Series`, what each line holds and how many items
each kind has.

The generator reads the Python with `python3` and
[inventory.py](../../../../api/generator/python/inventory.py), so no Python package needs
installing. `python3` must be at least the oldest Python that this release supports, which is 3.11.

The docstring of `inventory.py` gives the rules for private helpers and for a parameter that
keeps its default. The generator reads the binding in `vendor/polars/crates/polars-python` with a
Rust parser. It reads the Rust API from the other Polars audits as they are on disk. The option
`--polars` writes the three Rust audits of Polars first and then `api/polars/python.txt`. The option
`--crate python` writes the Python audit alone, from the Rust audits as they are.

## Refresh the audits after a change

After a change to the public API of the core or of a crate, refresh the audits that it affects.
Do the same after a Polars upgrade and after a change to the Polars features:

```sh
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --crate dageist-editor
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --polars
```

A command with no selector refreshes every audit. Read the diff and explain each change from its
source change. A Polars upgrade shows each item that was added, removed or changed, and each
feature that was turned on or off. Put the source change and the refreshed audits in one pull request.

## Check the tool

The generator has a workspace of its own, with its own lock file. The toolchain of the product
workspace applies to it too:

```sh
cargo test --offline --locked --manifest-path api/generator/Cargo.toml
cargo clippy --offline --locked --manifest-path api/generator/Cargo.toml --all-targets -- -F unsafe-code -D warnings
cargo fmt --manifest-path api/generator/Cargo.toml -- --check
```

Some tests are ignored. They run the pinned Cargo and rustdoc in small workspaces. These tests
cover the dependency audit, a release feature mismatch and a missing host feature. They also test
the release comparison on the host with `embedded-polars` left out. Run them after a change to the
way that the generator handles Cargo or rustdoc:

```sh
env -u CARGO_TARGET_DIR CARGO_NET_OFFLINE=true cargo test --offline --locked --manifest-path api/generator/Cargo.toml --lib -- --ignored
```

The check of the reference pages under `docs/reference/` belongs to the same tool. The
[command inventory](../../../../AGENTS.md#command-inventory) gives its command.
