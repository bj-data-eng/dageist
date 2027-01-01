# Dageist Repository Guide

Use `pisct:coordination` for delivery coordination and the task-appropriate
focused PISCT skill. Follow higher-priority instructions.

## Authority Split

This file owns repository discovery, product boundaries, the administration
conventions and command inventory.
Crate-local `AGENTS.md` files, when present, supplement it with domain facts and
focused checks; they do not establish separate ownership or delivery workflows.
Keep guides as concise discovery maps. Detailed contracts belong with their
owning documentation/source; load only material relevant to the current task.

Use `pisct:tracking` for issues and labels, `pisct:pull-requests` for pull
requests and `pisct:pause-resume` for pause/resume handoffs, with the
conventions under [Administration](#administration). TypeScript
follows the Pragmatic TypeScript Guidelines (`pisct:pragmatic-typescript`);
its type check, lint and format check are required gates for every change
under `ui/`. The view is built with React, Tailwind CSS and Vite.

This repository's own skills are in [.agents/skills/](.agents/skills/):

- `dageist-catalogue` for any change to what the engine allows, refuses or
  reports.
- `dageist-engine` for the engine contract, the client, the worker, the run of a
  document, engine failures, and the tests and measurements at that boundary.
- `dageist-fuzz` for building, running and judging grids and campaigns.
- `dageist-host` for work in `crates/dageist-tauri`: its IPC commands, the
  bridge, the block frame, its build and its checks.
- `dageist-polars` for the pinned Polars and findings about Polars.
- `dageist-view` for work under `ui/`.

`.claude/skills/` holds identical copies of them; a change to a skill changes
both copies.

Every text dageist shows or holds follows [TERMINOLOGY.md](TERMINOLOGY.md): the
view, refusals and errors, documentation, comments, test names and identifiers.
It sets the standard terms, dageist's own terms and the parts of a message. New
text follows it now; [#463](https://github.com/bj-data-eng/dageist/issues/463)
brings existing text to it.

## Repository Identity And Ownership

This repository owns the host-independent `dageist` core in `src/`, the
graph model, the dataframe engine, the step document's text form and its
notation, the delta packs, the workspace on disk, the fuzz and grid framework,
the grids and campaign that hold the engine to Polars, and the host adapters
under `crates/`,
the React view in `ui/`, their contracts, manifests, tests, documentation and
shared tooling. Root owns workspace wiring and the core. The Tauri host owns
its window, webview configuration, IPC commands, the bridge that serves the
same commands to a browser and the view it serves. The
fuzz framework owns bounded generation, exhaustive grids, reduction, replay
and failure evidence; the domain cases stay with their consumers. The engine's
are in `dageist-polars-fuzz`, which owns the one way Polars is asked of a
step, the judge of a grid's cell, the world table, the axes derived from the
catalogue and the tables, the grids and the campaign target.

`vendor/polars` is the Polars project's source, pinned to a Python Polars
release tag. This repository owns which release it is pinned to, not its
content; never edit files inside it. The engine builds Polars from it with the
same features, crate patches, dependency versions and toolchain as that
release, checked by the API generator's release check. Moving it to another
release follows [the move procedure of the `dageist-polars` skill](.agents/skills/dageist-polars/references/move-polars.md).
Build with the toolchain in [rust-toolchain.toml](rust-toolchain.toml): the
nightly that Polars release is built with, moved with each Polars release. Keep
the workspace's declared Rust version at or below that toolchain's version.

This repository is public, so an issue or pull request body that names
another project's issue or pull request (`owner/repo#N` or its URL) adds an
entry to that item's timeline, and the merge commit repeats the body as a
second entry. Name it from the one dageist issue that tracks the matter, and
from a pull request body only where it matters. Keep it out of commit messages
and titles.

For the same reason, no issue, pull request, commit message or tracked file
describes the people who work on dageist, their work, their data or their
machines. A need is described generically, and an example uses names that are
made up or come from the [orders sample](samples/orders/workspace.json).
GitHub keeps every revision of an issue or pull request body in its public edit
history, and editing a body does not remove an earlier revision, so check the
text before it is first posted.

## Discover The Current Structure

Read the relevant sources below; manifests establish package/dependency facts
and current source establishes behavior.

| Fact | Authoritative source |
| --- | --- |
| Root identity, MSRV, lints, workspace/default members, Polars' crate patches | [Cargo.toml](Cargo.toml) |
| Rust toolchain | [rust-toolchain.toml](rust-toolchain.toml) |
| Rust formatting, comments included | [rustfmt.toml](rustfmt.toml) |
| Rust dependency resolution | [Cargo.lock](Cargo.lock) |
| Host identity and dependencies | [crates/dageist-tauri/Cargo.toml](crates/dageist-tauri/Cargo.toml) |
| Window, bundle, view location and content security policy | [crates/dageist-tauri/tauri.conf.json](crates/dageist-tauri/tauri.conf.json) |
| The host's commands, the bridge and the settings that `tauri.conf.json` cannot explain | [dageist-host skill](.agents/skills/dageist-host/SKILL.md), [host-configuration.md](.agents/skills/dageist-host/references/host-configuration.md) |
| Webview permissions | [crates/dageist-tauri/capabilities/](crates/dageist-tauri/capabilities/) |
| Polars adapter, dependencies and pinned features | [crates/dageist-polars/Cargo.toml](crates/dageist-polars/Cargo.toml) |
| The native access that only tests use, behind the adapter's `test-util` feature | [crates/dageist-polars/src/lib.rs](crates/dageist-polars/src/lib.rs), [engine.rs](crates/dageist-polars/src/engine.rs) |
| What the tests of several packages share without Polars: the fakes, the document builders, the helpers and the timing corpus | [crates/dageist-test-support/](crates/dageist-test-support/src/lib.rs) |
| Which packages are the application side, free of Polars, and the check that holds them to it | [api/check-application-side.py](api/check-application-side.py) |
| Shared schemas, scalars, handles, requests and engine operations | [crates/dageist-engine-contract/src/lib.rs](crates/dageist-engine-contract/src/lib.rs) |
| The limits the engine holds a request to, and its typed refusals | [crates/dageist-engine-contract/src/limits.rs](crates/dageist-engine-contract/src/limits.rs), [worker admission](crates/dageist-polars/src/engine_worker/operations.rs) |
| The time the host lets each kind of work take; every request carries its caller's deadline | [crates/dageist-tauri/src/budget.rs](crates/dageist-tauri/src/budget.rs), [request.rs](crates/dageist-engine-contract/src/request.rs) |
| Engine frame bounds, checksum and compatibility digest | [crates/dageist-engine-contract/src/wire/](crates/dageist-engine-contract/src/wire/mod.rs) |
| Fuzz framework identity, features and dependencies | [crates/dageist-fuzz/Cargo.toml](crates/dageist-fuzz/Cargo.toml) |
| The mechanics of a grid: axes, cells, judging on threads, `Known` lines and the tally | [crates/dageist-fuzz/src/grid/](crates/dageist-fuzz/src/grid/mod.rs) |
| What holds the engine to Polars: the asker, the judge, the world, the literals, the contexts, the time-zone strings and the axes; the grids and the campaign target | [crates/dageist-polars/fuzz/](crates/dageist-polars/fuzz/src/lib.rs), [tests/grids/](crates/dageist-polars/fuzz/tests/grids/main.rs), [tests/allowed_fuzz/](crates/dageist-polars/fuzz/tests/allowed_fuzz/main.rs) |
| Fuzz framework front door, provenance and verification guidance | [crates/dageist-fuzz/src/lib.rs](crates/dageist-fuzz/src/lib.rs), [README](crates/dageist-fuzz/README.md), [crate guide](crates/dageist-fuzz/AGENTS.md) |
| Catalogue entries, parameter kinds, rules and measured classes | [crates/dageist-catalog/src/lib.rs](crates/dageist-catalog/src/lib.rs), [allowed/](crates/dageist-catalog/src/allowed/mod.rs) |
| Native builders and words shown by the step editor | [crates/dageist-polars/src/catalog/](crates/dageist-polars/src/catalog/mod.rs), [en.toml](crates/dageist-editor/src/catalog/en.toml) |
| Engine frames, messages and compatibility digest | [contract wire module](crates/dageist-engine-contract/src/wire/mod.rs), [catalogue compatibility composition](crates/dageist-catalog/src/engine_compatibility.rs) |
| The subprocess engine supervisor and native worker entry points | [client](crates/dageist-engine-client/src/lib.rs), [shared worker](crates/dageist-polars/src/engine_worker/mod.rs), [standalone binary](crates/dageist-polars/src/bin/dageist-polars-engine.rs), [host startup](crates/dageist-tauri/src/startup.rs) |
| What the window shows of the machine's and the worker's memory: the reading, the question the worker answers beside its work, and the host command | [client](crates/dageist-engine-client/src/memory.rs), [contract](crates/dageist-engine-contract/src/memory.rs), [worker](crates/dageist-polars/src/engine_worker/memory.rs), [host](crates/dageist-tauri/src/memory.rs), [view](ui/apps/desktop/src/MemoryStatus.tsx) |
| The step document, its editing and its validation walk | [crates/dageist-editor/src/document/](crates/dageist-editor/src/document/mod.rs) |
| The notation of a step document's text form, its tree with line and column spans and its printing, without Polars | [crates/dageist-syntax/src/](crates/dageist-syntax/src/lib.rs); its fuzz target [tests/notation_fuzz/](crates/dageist-syntax/tests/notation_fuzz/main.rs) |
| Native document execution and counted replay | [crates/dageist-polars/src/execution.rs](crates/dageist-polars/src/execution.rs) |
| A step document written as Polars-style text and read back against the catalogue | [crates/dageist-text/src/](crates/dageist-text/src/lib.rs), [read.rs](crates/dageist-text/src/read.rs), [write.rs](crates/dageist-text/src/write.rs) |
| The graph's nodes, references, layout, edits and structural checks, without Polars | [crates/dageist-graph/src/](crates/dageist-graph/src/lib.rs) |
| Git packs whose objects are stored as deltas against bases the caller names, written through gix-pack | [crates/dageist-pack/src/](crates/dageist-pack/src/lib.rs), [delta.rs](crates/dageist-pack/src/delta.rs) |
| A workspace's files, their format and their reading through edits; its commits, a node's history and its packing | [crates/dageist-workspace/src/](crates/dageist-workspace/src/lib.rs), [files.rs](crates/dageist-workspace/src/files.rs), [store.rs](crates/dageist-workspace/src/store.rs) |
| The sample workspace the application opens on, the build step that embeds it and its unpacking into the application's data folder | [samples/orders/](samples/orders/workspace.json), [build.rs](crates/dageist-tauri/build.rs), [sample_workspace.rs](crates/dageist-tauri/src/sample_workspace.rs), [folders.rs](crates/dageist-tauri/src/folders.rs); its test [tests/sample.rs](tests/sample.rs) |
| The session (graph, layout, each transform's document and their revisions), working the graph out, and the session saved to a workspace with each edit's commit message | [src/](src/lib.rs), [session.rs](src/session.rs), [walk.rs](src/walk.rs), [messages.rs](src/messages.rs); its tests' files in [tests/corpus/](tests/corpus/) |
| Whether a source file is still the file observed, the worked-result cache and the prepared working rows with their scheduler | [source_stamp.rs](src/source_stamp.rs), [worked_cache.rs](src/worked_cache.rs), [preparations.rs](src/preparations.rs), [queue.rs](src/preparations/queue.rs), [input.rs](src/preparations/input.rs) |
| The sample workspace of the step editor's examples, which the gallery page draws, the script that writes its data and the test that every part has an example | [samples/gallery/](samples/gallery/workspace.json), [write_gallery_data.py](samples/write_gallery_data.py), [gallery.ts](ui/packages/steps/src/model/gallery.ts), [gallery.test.ts](ui/packages/steps/src/model/gallery.test.ts) |
| IPC commands and their serialized views; the graph view and its edits, the workspace state they run on, the file dialog, the error vocabulary and the commands on a transform's document by its id | [crates/dageist-tauri/src/](crates/dageist-tauri/src/main.rs), [graph.rs](crates/dageist-tauri/src/graph.rs), [workspace.rs](crates/dageist-tauri/src/graph/workspace.rs), [failure.rs](crates/dageist-tauri/src/failure.rs), [document.rs](crates/dageist-tauri/src/document.rs), [block.rs](crates/dageist-tauri/src/block.rs) (the frame of a table block) |
| The command line and the bridge that serves the commands to a browser | [cli.rs](crates/dageist-tauri/src/cli.rs), [bridge.rs](crates/dageist-tauri/src/bridge.rs) |
| The view's IPC calls, their shapes and the decoders that read what the host sends | [ui/packages/host/src/](ui/packages/host/src/contract.ts) |
| Snapshots of what the host's commands return, which the decoders' tests read | [ui/packages/host/fixtures/](ui/packages/host/fixtures/catalogue.json) |
| The requests that the view sends, which the host's tests read | [requests.test.ts](ui/packages/host/src/requests.test.ts), [requests.json](ui/packages/host/fixtures/requests.json) |
| The corpus of step documents the host writes for the view's tests, and how it is made | [crates/dageist-tauri/src/corpus/](crates/dageist-tauri/src/corpus/mod.rs), [the view's test of it](.agents/skills/dageist-view/references/what-the-editor-cannot-express.md#how-the-corpus-test-rebuilds-a-document) |
| What the step editor declares it cannot draw, and the four tests that hold it to the engine and the host | [limits.ts](ui/packages/steps/src/model/limits.ts), [the reference](.agents/skills/dageist-view/references/what-the-editor-cannot-express.md) |
| The view's packages and what each may depend on | each `package.json` under [ui/apps/](ui/apps/desktop/package.json) and [ui/packages/](ui/packages/) |
| The view's bundler and design tokens | [ui/apps/desktop/vite.config.ts](ui/apps/desktop/vite.config.ts), [ui/apps/desktop/src/styles.css](ui/apps/desktop/src/styles.css) |
| View toolchain, scripts and compiler settings | [ui/package.json](ui/package.json), [ui/package-lock.json](ui/package-lock.json), [ui/tsconfig.json](ui/tsconfig.json), [ui/tsconfig.node.json](ui/tsconfig.node.json) |
| View lint rules, formatter settings and test settings | [ui/.oxlintrc.json](ui/.oxlintrc.json), [ui/.oxfmtrc.json](ui/.oxfmtrc.json), [ui/vitest.config.ts](ui/vitest.config.ts) |
| Architecture and integration boundaries | [src/lib.rs](src/lib.rs), [the engine boundary](.agents/skills/dageist-engine/references/engine-boundary.md), [the view structure](.agents/skills/dageist-view/references/view-structure.md), [the host skill](.agents/skills/dageist-host/SKILL.md) |
| The terms every text uses, dageist's own terms and the parts of a refusal's message | [TERMINOLOGY.md](TERMINOLOGY.md) |
| Documentation navigation and source locations | [README.md](README.md), [docs/user-guide.md](docs/user-guide.md), [the packages page](docs/reference/packages.md) |
| Licensing and dependency attribution | [LICENSE](LICENSE), [NOTICE.md](NOTICE.md) |
| Public API audits, their targets and the pinned rustdoc toolchain | [api/generator/](api/generator/src/lib.rs) |
| Polars release source and the release it is pinned to | [.gitmodules](.gitmodules), the submodule's commit, [NOTICE.md](NOTICE.md), [the move procedure](.agents/skills/dageist-polars/references/move-polars.md) |

When sources disagree, report exact paths and revisions. Do not guess, silently
rewrite another authority, or widen the task to reconcile them.

## Product Boundary

Dageist is a Rust-first visual studio for dataframe pipelines. Users compose
sources, joins, transforms, aggregations and outputs such as tables, charts and
file sinks as a directed acyclic graph on a canvas. Follow the
[engine boundary](.agents/skills/dageist-engine/references/engine-boundary.md) for the engine and the
[host skill](.agents/skills/dageist-host/SKILL.md) for the host.

Rust owns application behavior: the graph model, validation, execution, state
and every value the view displays. Put that behavior in the core or in crates the
core depends on. The core never depends on a host. The Tauri host translates
core contracts into IPC commands and serializable views. The `bridge`
subcommand of the same binary serves those commands to a browser over local
HTTP, through the same functions, without a window; no command's behavior is
written twice. The view owns
presentation and input only: it renders what the host reports, forwards user
intent through IPC commands, holds no authoritative application state and
performs no data processing. The step editor writes its steps as a step
document and shows what the engine reports of it: previews, dtypes and refusals
are the engine's, and the view formats no value.

A step document is configuration, kept in a workspace's git history, and holds
no data: no sample values, expected results or cached rows. A short list literal
in a step, such as the values of an `is_in`, is configuration; a reference
table is a node connected to the step. Sample data stays out of code as well:
code added to a crate or the view holds no sample's names, rows or steps, which
belong in a sample workspace such as `samples/orders/` or `samples/gallery/`, or in a test's corpus;
[#194](https://github.com/bj-data-eng/dageist/issues/194) moves out what
remains.

The view is an npm workspace. The shell in `ui/apps/desktop` is the only place
features are composed. `ui/packages/host` is the only package that knows Tauri
or the bridge's transport.
`ui/packages/design` holds primitive components and knows no domain. Each
feature has its own package, exports one entry file and never imports another
feature. Follow the [view structure](.agents/skills/dageist-view/references/view-structure.md).
Decoders in `ui/packages/host` read what the host sends and refuse a value of
the wrong shape instead of trusting a type assertion.

Tauri is the host. Design for the best application on Tauri, not for how a
choice would move to another host. The core still never depends on the host,
because Rust owns the application's behavior, not because a host change is
planned.

Dageist is developed and tested on macOS. Code that touches files, locks, paths,
processes, dialogs or window chrome records any assumption that may not hold on
Windows in the body of
[#396](https://github.com/bj-data-eng/dageist/issues/396), for a later pass on
Windows.

## Backward Compatibility

Before the root `dageist` public API reaches v1.x.x, do not add or retain
compatibility/migration shims or machinery in any crate, the IPC protocol or
the view. Reaching v1 permits consideration, not automatic authorization.

## Administration

`pisct:tracking`, `pisct:pull-requests` and `pisct:pause-resume` supply the
method for issues and labels, pull requests and pause/resume handoffs. This
section holds this repository's conventions for them.

### Issues And Labels

[GitHub issues](https://github.com/bj-data-eng/dageist/issues), their labels,
state and native relationships are the progress record for completed work and
actionable future work in `bj-data-eng/dageist`. Use module → crate
contributions → bounded properties or tasks where that grouping fits the work.
A write through the API names `bj-data-eng/dageist` explicitly.

Labels are authoritative for crate names, ownership, accepted review and
priority.

| Dimension | Labels and assignment |
| --- | --- |
| Crates | Exact crate-name labels, including `dageist` for the root core crate. Work on the TypeScript view in `ui/` takes `dageist-tauri`, the host that owns it. Tag crates with actual work in scope, including removal, rather than every dependency mentioned. Preserve legitimate historical crate labels on closed issues. |
| Ownership | One of `crate-owned`, `cross-crate`, or `root-owned`. A consumer's direct adapter can be crate-owned; work requiring changes across owners is cross-crate. Workspace wiring and shared root tooling are root-owned unless the scope also spans other owners. |
| Review | `review-clean` records accepted required review for the issue's scope. The coordinator alone maintains it. |
| Priority | At most one of `P0`, `P1`, `P2`, `P3`, highest to lowest. |

Within authorized issue work, creating a missing label for a new implemented or
planned crate is authorized. Establish its exact name from the package manifest
or the accepted crate scope, use red `#b60205`, and give it a concise one-line
description of its responsibility. This authorizes the label, not implementation
of the crate or creation of unrelated label categories.

An issue that holds a bug of Polars takes the label `bug`. It takes no crate,
ownership or review label, because the fault belongs to Polars. Before the bug
is filed, the issue also takes one priority label, which estimates the level
that Polars' maintainers would give. After they give a level, the issue takes
that one. Its type and its field `Upstream Repo` give the state and the project.
[The reference of the `dageist-polars`
skill](.agents/skills/dageist-polars/references/prepare-a-polars-issue.md) gives
the procedure. If the issue is closed as not planned, it also takes
`not-planned`.

Close explicitly excluded work as **not planned** and apply `not-planned`. The
Architecture Coordinator thread is the current contact for architecture
questions.

### Pull Requests

Changes land on `main` through pull requests, by the branch, landing and
readback convention of `pisct:pull-requests`. Apply `review-clean` before
creating the pull request that closes an issue.

Pull request text, commit messages and tracked files other than README and
`AGENTS.md` files name no development tools and carry no "Generated with"
lines or co-author trailers. The required check "No tool names in text,
commits or files" also rejects a short list of banned words anywhere in them,
test data and identifiers included;
[pr-hygiene.yml](.github/workflows/pr-hygiene.yml) holds both lists and the
paths each exempts. Before creating the pull request, match the same patterns,
case-insensitively, against the files (`git grep`), the paths (`git ls-files`)
and the branch's commit messages (`git log`).

The default-branch ruleset requires a pull request, allows merge commits only,
rejects direct and non-fast-forward pushes to `main`, and requires the branch
to be up to date with `main` with its required status checks passing: "Branch
follows branch/<topic>", "One closing keyword per issue", and "No tool names in
text, commits or files". The checks stay those of the pull request hygiene
workflow: add no code scanning, build, test or other job unless the user asks,
since testing is local.

### Working Material

Keep owned drafts, captured output, API inputs and local handoffs in ignored
`tmp/`, using a topic or issue subdirectory for related work. The method for
scratch files, build caches and cleanup is the working-material reference of
`pisct:coordination`. A worktree's `target/` grows to hundreds of gigabytes over
several [batches](.agents/skills/dageist-catalogue/SKILL.md). Within cleanup
authority and only for targets you own, after a batch lands, delete that
worktree's `incremental` folders and the `build/` folders older than the batch,
and delete the targets of your merged or idle worktrees and review copies. Ask
before deleting any other target. Preserve required
standards provenance and raw source-fixture data. The pause and resume rules
cover pauses in the work only; they do not affect technical requirements for
paused animations or other modeled states.

## Generated Artifacts

Source remains authoritative; never hand-edit generated artifacts.

| Artifact | Owner and procedures |
| --- | --- |
| Raster icons in `crates/dageist-tauri/icons/` | [icon procedure](.agents/skills/dageist-host/references/regenerate-the-icons.md) from `icon.svg` |
| `ui/package-lock.json` | npm, from [ui/package.json](ui/package.json) |
| `ui/dist/` (ignored) | `npm --prefix ui run build` |
| `ui/packages/host/fixtures/requests.json` | the view's test `requests.test.ts`, from what both transports of the view send; refresh it with `npm --prefix ui run test -- packages/host/src/requests.test.ts --update`, then run the host's tests |
| The other files of `ui/packages/host/fixtures/` | the host's snapshot tests, each from what its command returns; [the host snapshots page](docs/reference/host-snapshots.md) lists each test, its files, its refresh command and the steps after a refresh |
| `docs/reference/catalogue.md` | the test `the_catalogue_reference_is_what_the_catalogue_says` of `dageist-editor`, from the catalogue, the doc comments of its enums and the words of `en.toml`; refresh it with `DAGEIST_REFRESH_CATALOGUE_REFERENCE=1 cargo test --offline --locked -p dageist-editor --test catalogue_reference` |
| `docs/reference/host-snapshots.md` | the test `snapshot::tests::the_reference_page_is_what_the_registry_holds` of `dageist-tauri`, from the registry in [snapshot.rs](crates/dageist-tauri/src/snapshot.rs); refresh it with `DAGEIST_REFRESH_HOST_SNAPSHOTS_REFERENCE=1 cargo test --offline --locked -p dageist-tauri snapshot::tests::the_reference_page_is_what_the_registry_holds` |
| `docs/reference/packages.md`, `docs/reference/grids.md` | [api/generator/](api/generator/src/lib.rs), from `cargo metadata`, the `package.json` files under `ui/` and the grid files of `dageist-polars-fuzz`; refresh them with `CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --write-reference` |
| `crates/dageist-tauri/gen/` (ignored) | `tauri-build`, during any build of `dageist-tauri` |
| `crates/dageist-fuzz/tests/fixtures/subject/Cargo.lock` | Cargo, from the standalone fixture workspace's manifests; refresh it with the fixture's own Cargo command, never through the root workspace |
| `api/catalogue/` | The `tables` test target in `dageist-polars-fuzz` runs the catalogue in Polars; [refresh procedure](.agents/skills/dageist-catalogue/references/refresh-the-tables.md). The build script of `dageist-catalog` packs it into the copy that the library embeds, which is not committed |
| `api/public-api.txt`, `api/crates/*.txt`, `api/polars/*.txt` | [api/generator/](api/generator/src/lib.rs); [audit procedures](.agents/skills/dageist-polars/references/public-api-audits.md) |
| `api/generator/Cargo.lock` | Cargo, from [api/generator/Cargo.toml](api/generator/Cargo.toml) |

API generation audits the root crate and each `crates/dageist-*` crate that has
a library. It audits the Polars crates whose API the steps are built from, with
the features a build of `dageist-tauri` resolves; a Polars upgrade or a change
of those features is refreshed and reviewed with its source change. It also
traces the Python API of that release through its binding to those crates, in
`api/polars/python.txt`, reading the Python with `python3`. The generator is a
separate workspace with its own lock file. API auditing is explicit
maintenance, separate from normal product checks.

## Verifying A Change

Every change to what the engine allows, refuses or reports, and every brief
that implements or reviews one, follows `dageist-catalogue`, in
[.agents/skills/](.agents/skills/dageist-catalogue/SKILL.md): grids judged by
Polars as the evidence, quick grids, the review before the long checks, the last
run of each affected check, and what review rounds have found.

## Command Inventory

`default-members = ["."]` limits unqualified Cargo commands to the core.
Product packages share the root lockfile.

Do not run blanket workspace tests. While only this repository's work uses the
machine, keep Cargo's default parallelism. Do this also when several Cargo
commands run at the same time, in this worktree or in other worktrees and
sessions of this repository. When another project also builds, give each
concurrent Cargo command one build job with `-j 1`. Start no heavy build or
campaign while `pisct host status` reports less than about 120 GB of free disk.
Keep default test parallelism unless host status recommends a limit.

The root manifest sets the build profiles. A debug build has light optimisation,
with debug assertions and overflow checks on. It runs the tests about as fast as
a release build. `--release` builds as Polars builds its wheels and takes the
longest. With `--profile measure`, Polars runs as its release does. This profile
is for the tables and the campaigns. Every profile unwinds on a panic, as the
[`dageist-polars` skill](.agents/skills/dageist-polars/SKILL.md) requires. [The
build profiles
reference](.agents/skills/dageist-polars/references/build-profiles.md) gives the
reasons and the measurements.

Core checks from the repository root. The integration tests inject the native
adapter.

```sh
cargo check --offline --locked -p dageist
cargo test --offline --locked -p dageist
cargo clippy --offline --locked -p dageist --all-targets --no-deps -- -F unsafe-code -D warnings
cargo fmt --all -- --check
```

Graph checks from the repository root. The crate does not depend on Polars:

```sh
cargo test --offline --locked -p dageist-graph
cargo clippy --offline --locked -p dageist-graph --all-targets --no-deps -- -F unsafe-code -D warnings
```

Pack checks from the repository root. The crate does not depend on Polars. Its
tests run `git` to verify the packs it writes:

```sh
cargo test --offline --locked -p dageist-pack
cargo clippy --offline --locked -p dageist-pack --all-targets --no-deps -- -F unsafe-code -D warnings
```

Syntax checks from the repository root. The crate does not depend on Polars. Its
tests include the notation fuzz target, which runs through `dageist-fuzz`:

```sh
cargo test --offline --locked -p dageist-syntax
cargo clippy --offline --locked -p dageist-syntax --all-targets --no-deps -- -F unsafe-code -D warnings
```

Text checks from the repository root use the portable text and editor crates.
The native comparison lives in the harness's
[`text_execution` target](crates/dageist-polars/fuzz/tests/text_execution.rs).
The host's corpus tests write each document as text and read it back.

```sh
cargo test --offline --locked -p dageist-text
cargo clippy --offline --locked -p dageist-text --all-targets --no-deps -- -F unsafe-code -D warnings
```

Workspace checks from the repository root. The crate does not depend on Polars.
Its tests run `git` to check the repositories they make:

```sh
cargo test --offline --locked -p dageist-workspace
cargo clippy --offline --locked -p dageist-workspace --all-targets --no-deps -- -F unsafe-code -D warnings
```

Contract and catalogue checks from the repository root. Their normal
dependencies exclude Polars:

```sh
cargo test --offline --locked -p dageist-engine-contract -p dageist-catalog
cargo clippy --offline --locked -p dageist-engine-contract -p dageist-catalog --all-targets --no-deps -- -F unsafe-code -D warnings
```

Editor checks from the repository root. Its tests use neutral schemas, values
and scripted question replies without a Polars dependency.

```sh
cargo test --offline --locked -p dageist-editor
cargo clippy --offline --locked -p dageist-editor --all-targets --no-deps -- -F unsafe-code -D warnings
```

Adapter checks from the repository root. Its tests exercise native Polars
through the adapter's own contracts. The native access that only tests use is
behind the adapter's `test-util` feature, which is off by default. The adapter's
own tests turn the feature on in their dependency, as does each package that
tests against the engine. The audited API holds none of this access. With the
feature, the builders of `sample` and `list.sample` limit a sample with
replacement to a thousand values and a fraction of 3. Thus, a test that asks for
more fails small. The product is built without the feature and has no such
check. What the tests of several packages share without Polars is in
`dageist-test-support`, and no package includes another's test file.

```sh
cargo test --offline --locked -p dageist-polars
cargo clippy --offline --locked -p dageist-polars --all-targets --no-deps -- -F unsafe-code -D warnings
```

[Check allocator selection](.agents/skills/dageist-polars/references/build-profiles.md#the-allocator)
for each executable that runs Polars.

The engine's native test harness, from the repository root. The package `dageist-polars-fuzz` is a workspace
member outside `default-members`, so name it. It builds Polars. The editor, adapter and text integration targets
are `adapter_clients`, `document`, `editor_queries` and `text_execution`. The `tables` target owns the measured
artifacts. The other targets cover questions (`ask`), framework contracts (`framework`), the grids (`grids`) and
the campaign target's fixed seed and kept cases (`allowed_fuzz`). Run the grids at `DAGEIST_GRID_SCALE=quick`
unless the user asks for every cell. A run of every cell takes the longest. `DAGEIST_GRID_SAMPLE` projects the
time of a full run. Until the catalogue is complete, a change runs only its [focused
grids](.agents/skills/dageist-catalogue/SKILL.md#run-only-the-focused-grids). The first command below also runs all
grids, so do not use it until then. Run each other affected target of the package with `--lib` or `--test`. The
campaigns are ignored and run on request, as [the campaigns
reference](.agents/skills/dageist-fuzz/references/campaigns.md) says. `python_builder_oracle` runs generated
documents through the released Python Polars. It is ignored and runs on request in a verified Python environment,
as [the oracle reference of the `dageist-polars`
skill](.agents/skills/dageist-polars/references/check-builder-results.md) says. The campaign target's fixed seed
and kept cases also run in the profile `measure`. The debug run is a stricter pass, as [the campaigns
reference](.agents/skills/dageist-fuzz/references/campaigns.md) says:

```sh
DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz
cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz
cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test tables the_committed_tables_are_what_polars_gives
cargo clippy --offline --locked -p dageist-polars-fuzz --all-targets --no-deps -- -F unsafe-code -D warnings
```

The real worker, which is the process that the application runs, can also judge a grid's cells a second time.
`DAGEIST_GRID_WORKER` asks for this check and names the worker by absolute path. The check is optional and runs on
request. No change requires it. A grid not wired for it says `worker parity: not wired into this grid` in its
tally. A panic, a failing value, a worker that ends and a cell with no answer in time are each an outcome of the
cell. A `Known` line names such an outcome with its reason, like any other outcome. The module doc of
[parity.rs](crates/dageist-polars/fuzz/src/parity.rs) holds the names of the outcomes and the words of the tally.
The module [panics.rs](crates/dageist-polars/fuzz/src/panics.rs) holds the panics. [The worker parity
reference](.agents/skills/dageist-fuzz/references/worker-parity.md) holds the cost and the commands.

```sh
cargo build --offline --locked --profile measure -p dageist-polars --bin dageist-polars-engine
DAGEIST_GRID_WORKER="$PWD/target/measure/dageist-polars-engine" DAGEIST_GRID_SAMPLE=1500 \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test grids
```

Worker startup checks from the repository root. The
[check-the-worker reference](.agents/skills/dageist-engine/references/check-the-worker.md)
says what each of these checks covers. It also names `worker_memory`,
`worker_readings` and `engine_settings`, which the adapter checks above run.
Build the view before running the host dispatch checks.

```sh
cargo test --offline --locked -p dageist-engine-client
cargo test --offline --locked -p dageist-polars --lib engine_worker::
cargo test --offline --locked -p dageist-polars --test worker_questions
cargo test --offline --locked -p dageist-polars --test worker_panics
cargo test --offline --locked -p dageist-tauri --no-default-features --test worker_dispatch
cargo test --offline --locked -p dageist-tauri --features embedded-polars --test worker_dispatch
cargo clippy --offline --locked -p dageist-engine-client --all-targets --no-deps -- -F unsafe-code -D warnings
python3 api/check-polars-allocators.py
```

View checks from the repository root. `npm --prefix ui ci --offline` restores
`ui/node_modules/` from the local npm cache:

```sh
npm --prefix ui ci --offline
npm --prefix ui run check
npm --prefix ui run lint
npm --prefix ui run format:check
npm --prefix ui run build
npm --prefix ui run test
```

`lint` first runs `ui/scripts/boundaries.mjs` for what a rule cannot say. A
package imports only what its own `package.json` declares. Only `@dageist/host`
names Tauri's global. The lint's import restrictions keep a feature from
importing another feature and everything outside the host from importing Tauri.

`test` is Vitest. It tests the view's data layers only: the decoders in
`ui/packages/host` and pure preparation functions. These tests use the fixtures
written from Rust, with expectations written by hand. One test goes the other
way and writes the requests of the view for the host's tests. React components
have no tests. The lint denies warnings and reports unused suppressions.
`npm --prefix ui run format` rewrites files. `format:check` only reports.

Fuzz framework checks from the repository root. The crate is a workspace member
outside `default-members`, so name it. No production crate depends on it.
Consumers use it through a dev-dependency or an owner-local `fuzz/` package. The
[crate guide](crates/dageist-fuzz/AGENTS.md) and
[README](crates/dageist-fuzz/README.md) own the campaign and sanitizer
procedures:

```sh
cargo test --offline --locked -p dageist-fuzz
cargo test --offline --locked -p dageist-fuzz --all-features
cargo clippy --offline --locked -p dageist-fuzz --all-targets --all-features --no-deps -- -F unsafe-code -D warnings
```

Host checks embed `ui/dist/`, so build the view first:

```sh
cargo test --offline --locked -p dageist-tauri
cargo test --offline --locked -p dageist-tauri --features embedded-polars --test real_worker
cargo clippy --offline --locked -p dageist-tauri --all-targets --no-deps -- -F unsafe-code -D warnings
```

The `real_worker` target serves the sample workspace through the worker the `embedded-polars` host starts
for itself, as [the host check reference](.agents/skills/dageist-host/references/check-the-host.md#check-the-host-through-a-real-worker) says.

API audit checks from the repository root. The tool's own tests and its fixtures that run Cargo and rustdoc are in
the [audit procedures](.agents/skills/dageist-polars/references/public-api-audits.md#check-the-tool). The last
command [checks that the application side has no Polars](api/check-application-side.py). Only the adapter, the
harness and the host have a package built from `vendor/polars` in their dependency trees.

```sh
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --check
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --check-release
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --check-reference
python3 api/check-application-side.py
```

Run the release check after any change to a manifest, `Cargo.lock`,
`rust-toolchain.toml` or `vendor/polars`. Polars' crates are built from
`vendor/polars` by path, so Cargo prints their own compiler warnings. These
warnings are Polars', not dageist's, and do not fail the checks.

`cargo run --offline --locked -p dageist-tauri` opens the native application
window and runs until it is closed. It is not a finite check. Do not supervise
it as one. Ordinary development uses a separate `measure` worker. The
`embedded-polars` feature builds the release host with its own worker entry. See
[the build and launch
commands](.agents/skills/dageist-host/references/build-and-launch.md).

`cargo run --offline --locked -p dageist-tauri -- bridge` serves the host's
commands to a browser on `127.0.0.1` and runs until it is stopped. It is a
long-running process, not a finite check. Start it for the browser preview. When
a task starts it, bound its lifetime. Stop it afterwards.
