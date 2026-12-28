# Packages

This page lists the Cargo packages of the workspace and the npm packages of the view, with the dependencies between them.

> The module [`api/generator/src/reference/packages.rs`](../../api/generator/src/reference/packages.rs) of the API generator writes this page from `cargo metadata` and the `package.json` files under `ui/`. Do not edit this page. To refresh it, run `cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --write-reference`.

## Cargo Packages

Each row is a member of the workspace in [Cargo.toml](../../Cargo.toml). The description is the `description` field of the manifest of the package.

| Package | Manifest | Description |
| --- | --- | --- |
| `dageist` | [Cargo.toml](../../Cargo.toml) | A studio for dataframe pipelines, each one a graph of nodes on a canvas. Rust owns the behavior of the application. |
| `dageist-catalog` | [crates/dageist-catalog/Cargo.toml](../../crates/dageist-catalog/Cargo.toml) | The catalogue, the validation of each argument and the measured rules of what Polars allows. |
| `dageist-editor` | [crates/dageist-editor/Cargo.toml](../../crates/dageist-editor/Cargo.toml) | Edits a step document and validates it. |
| `dageist-engine-client` | [crates/dageist-engine-client/Cargo.toml](../../crates/dageist-engine-client/Cargo.toml) | A blocking client that starts the engine worker as a child process and supervises it. |
| `dageist-engine-contract` | [crates/dageist-engine-contract/Cargo.toml](../../crates/dageist-engine-contract/Cargo.toml) | The runtime models, operation data and editor questions that the dageist engines share. |
| `dageist-fuzz` | [crates/dageist-fuzz/Cargo.toml](../../crates/dageist-fuzz/Cargo.toml) | Bounded fuzz campaigns and reproducible verification for dageist. |
| `dageist-graph` | [crates/dageist-graph/Cargo.toml](../../crates/dageist-graph/Cargo.toml) | The graph of a dageist pipeline: its nodes, the references between them, its layout and its edits. |
| `dageist-pack` | [crates/dageist-pack/Cargo.toml](../../crates/dageist-pack/Cargo.toml) | Git packs, written through gix-pack, that store each new object as a delta against a base that the caller names. |
| `dageist-polars` | [crates/dageist-polars/Cargo.toml](../../crates/dageist-polars/Cargo.toml) | The dataframe engine of dageist: Polars query plans, working windows and Arrow output. |
| `dageist-polars-fuzz` | [crates/dageist-polars/fuzz/Cargo.toml](../../crates/dageist-polars/fuzz/Cargo.toml) | Grids and campaigns that check the engine's tables and validation walk against Polars. |
| `dageist-syntax` | [crates/dageist-syntax/Cargo.toml](../../crates/dageist-syntax/Cargo.toml) | The notation of dageist's steps, a subset of Python's expressions: its tokens, its tree with line and column spans and its printing, without Polars. |
| `dageist-tauri` | [crates/dageist-tauri/Cargo.toml](../../crates/dageist-tauri/Cargo.toml) | The host: the Tauri 2 desktop adapter for the dageist core. |
| `dageist-test-support` | [crates/dageist-test-support/Cargo.toml](../../crates/dageist-test-support/Cargo.toml) | The fakes, builders and corpus that the tests of several dageist packages share, without Polars. |
| `dageist-text` | [crates/dageist-text/Cargo.toml](../../crates/dageist-text/Cargo.toml) | Writes a step document as Polars-style text and reads it back strictly against the catalogue. |
| `dageist-workspace` | [crates/dageist-workspace/Cargo.toml](../../crates/dageist-workspace/Cargo.toml) | A graph's workspace: its files on disk in a git repository, a commit for each edit, a pack after a set number of them and the history of each node. |

## Dependencies Between Cargo Packages

The cells name packages of this workspace. Each manifest lists the remaining dependencies with their versions.

| Package | Dependencies | Development dependencies |
| --- | --- | --- |
| `dageist` | `dageist-editor`, `dageist-engine-contract`, `dageist-graph`, `dageist-workspace` | `dageist-fuzz` with `property`, `dageist-polars` with `test-util` |
| `dageist-catalog` | `dageist-engine-contract`, `dageist-engine-contract` (build) | — |
| `dageist-editor` | `dageist-catalog`, `dageist-engine-contract` | `dageist-test-support` |
| `dageist-engine-client` | `dageist-engine-contract` | `dageist-fuzz` with `property` |
| `dageist-engine-contract` | — | `dageist-fuzz` with `property` |
| `dageist-fuzz` | — | — |
| `dageist-graph` | — | — |
| `dageist-pack` | — | `dageist-fuzz` with `property` |
| `dageist-polars` | `dageist-catalog`, `dageist-engine-contract` | `dageist-editor`, `dageist-engine-client`, `dageist-polars` with `test-util`, `dageist-test-support` |
| `dageist-polars-fuzz` | `dageist-catalog`, `dageist-editor`, `dageist-engine-client`, `dageist-engine-contract`, `dageist-fuzz` with `property`, `dageist-polars` with `test-util` | `dageist-test-support`, `dageist-text` |
| `dageist-syntax` | — | `dageist-fuzz` with `property` |
| `dageist-tauri` | `dageist`, `dageist-catalog`, `dageist-editor`, `dageist-engine-client`, `dageist-engine-contract`, `dageist-graph`, `dageist-polars` (turned on by `embedded-polars`), `dageist-text` | `dageist-fuzz` with `property`, `dageist-polars` with `test-util`, `dageist-test-support` |
| `dageist-test-support` | `dageist-editor`, `dageist-engine-contract` | — |
| `dageist-text` | `dageist-catalog`, `dageist-editor`, `dageist-engine-contract`, `dageist-syntax` | `dageist-test-support` |
| `dageist-workspace` | `dageist-graph`, `dageist-pack` | — |

## Features And Polars

Next to each feature is the list of what it turns on. The column "Polars" shows where a package built from `vendor/polars` is in the dependency tree, with every feature on. [api/check-application-side.py](../../api/check-application-side.py) sets the packages that can have Polars in their tree.

| Package | Features | In `default-members` | Polars |
| --- | --- | --- | --- |
| `dageist` | — | Yes | In its tests |
| `dageist-catalog` | — | No | No |
| `dageist-editor` | — | No | No |
| `dageist-engine-client` | — | No | No |
| `dageist-engine-contract` | — | No | No |
| `dageist-fuzz` | `coverage` (`dep:arbitrary`), `execution` (`dep:clap`, `dep:ctrlc`), `property` (`dep:proptest`, `dep:proptest-state-machine`) | No | No |
| `dageist-graph` | — | No | No |
| `dageist-pack` | — | No | No |
| `dageist-polars` | `test-util` | No | In its build |
| `dageist-polars-fuzz` | — | No | In its build |
| `dageist-syntax` | — | No | No |
| `dageist-tauri` | `embedded-polars` (`dep:dageist-polars`) | No | In its build |
| `dageist-test-support` | — | No | No |
| `dageist-text` | — | No | No |
| `dageist-workspace` | — | No | No |

## npm Packages

The rows are the npm workspace in [ui/package.json](../../ui/package.json) and each package in it. The column "Depends on" names other packages of the view. Each `package.json` lists the remaining dependencies with their versions.

| Package | Manifest | Description | Depends on |
| --- | --- | --- | --- |
| `@dageist/canvas` | [ui/packages/canvas/package.json](../../ui/packages/canvas/package.json) | The canvas: the node, what supplies its inputs and the wires between them, drawn as boxes that the user can move. | `@dageist/design`, `@dageist/host` |
| `@dageist/design` | [ui/packages/design/package.json](../../ui/packages/design/package.json) | The design tokens and primitive components that every dageist feature shares. | — |
| `@dageist/desktop` | [ui/apps/desktop/package.json](../../ui/apps/desktop/package.json) | The dageist shell, which composes the features into the application window. | `@dageist/canvas`, `@dageist/design`, `@dageist/host`, `@dageist/steps`, `@dageist/table` |
| `@dageist/host` | [ui/packages/host/package.json](../../ui/packages/host/package.json) | The one connection of the view to the dageist host: the IPC calls, the shapes of their answers and the Arrow stream of a block. | — |
| `@dageist/steps` | [ui/packages/steps/package.json](../../ui/packages/steps/package.json) | A transform as a list of steps, each one made of parts that the user can swap. The package holds the table beside the list and the window that edits the steps. | `@dageist/design`, `@dageist/host` |
| `@dageist/table` | [ui/packages/table/package.json](../../ui/packages/table/package.json) | The table viewer, which fetches blocks of strings from the host to scroll through a table of any size. | `@dageist/design`, `@dageist/host` |
| `dageist-ui` | [ui/package.json](../../ui/package.json) | The React view that the dageist host serves. | — |
