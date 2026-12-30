---
name: dageist-polars
description: Work on the Polars that dageist builds and on findings about Polars itself. The work includes the release pinned in vendor/polars, its build and the Python Polars that dageist compares the build with. Use when you move the pin, change manifests or build profiles, probe Python Polars, or meet a Polars panic or bug.
---

# Dageist Polars

The repository guide says what `vendor/polars` is. It also lists the checks
that a change to a manifest, `Cargo.lock`, `rust-toolchain.toml` or
`vendor/polars` runs. The references below give the procedures. This skill
holds the matters that they leave to judgement:

- [set-up-the-python-oracle.md](references/set-up-the-python-oracle.md): set up
  the verified Python Polars environment.
- [check-builder-results.md](references/check-builder-results.md): check the
  builders' results against Python Polars.
- [check-against-the-release.md](references/check-against-the-release.md):
  check the build against the Polars release.
- [build-profiles.md](references/build-profiles.md): the build profiles, the
  application side and the allocator check.
- [public-api-audits.md](references/public-api-audits.md): check and refresh the
  public API audits.
- [move-polars.md](references/move-polars.md): move Polars to a new release.
- [prepare-a-polars-issue.md](references/prepare-a-polars-issue.md): turn a
  finding about Polars into an issue that is ready to file.

## Get The Source In A Worktree

- A new linked worktree starts with an empty `vendor/polars`, and nothing
  that builds Polars can build there. To fill the folder, run
  `git submodule update --init vendor/polars` from the root of the worktree.
  The download of the pinned commit from the Polars repository is a standard
  step. An agent runs it and does not ask the user. `.gitmodules` keeps the
  submodule shallow. Its repository goes in
  `.git/worktrees/<name>/modules/polars` of the main checkout.
- Check the submodule with `git submodule status vendor/polars`. The correct
  line starts with a space and names the pinned commit. A `-` means the folder
  is empty, and a `+` means it holds another commit. A shallow submodule has
  no tags. For this reason, the line shows the commit instead of the `py-*`
  tag.
- The worktree builds into its own `target/`. Do not point it at the build
  cache of the main checkout.

## Build Polars As Its Release Does

- dageist builds Polars with exactly the features, crate patches, dependency
  versions and toolchain of the Python Polars release in `vendor/polars`. This
  makes the two comparable. Never choose a subset of the Polars features to
  fit the current needs of the engine. The feature list comes from the release
  itself, as [moving Polars](references/move-polars.md) derives it. Each time
  the pin moves, derive the list again.
- The user decides each departure from the features, crate patches,
  dependency versions or toolchain of the release. The
  [release check](references/check-against-the-release.md) lists each
  expected one with its reason.
- Every profile unwinds on a panic, because Polars' streaming executor and
  the engine catch panics. When you build or measure, never use
  `panic = "abort"`. This instruction also applies to a build that you keep
  only for comparison. Work on size or speed uses only strip, LTO, codegen
  units and the optimisation level.
  [The build profiles](references/build-profiles.md) give the measurements for
  each setting.
- The notes in
  [`left_out.rs`](../../../crates/dageist-catalog/src/left_out.rs) keep items
  out of the catalogue. After the pin moves, check this file against the new
  release. Polars may have fixed a panic that a note records.
- Rebuild the history of a branch only with commands that act on commits,
  such as `rebase` and `cherry-pick`. Never use a reset, clean or checkout over
  `vendor/polars` for this work. After the rebuild, the new tip has the same
  tree as the old one. In every new commit,
  `git ls-tree <commit> vendor/polars .gitmodules` shows the same gitlink and
  `.gitmodules` blob. The line of `git submodule status vendor/polars` still
  starts with a space.

## Ask Python Polars

- The oracle is the verified environment that
  [its reference](references/set-up-the-python-oracle.md) sets up from the
  wheels of the release.
- `tmp/python` of the main checkout holds the Python Polars of the release,
  for quick experiments. Before you install anything else into this folder, or
  delete it, get the approval of the user.
- Run a Python probe with `python -I`, under `pisct run --timeout-seconds N`.
  Ask Polars only for
  [a size that you have counted](../dageist-catalogue/SKILL.md#probe-polars-within-a-bound).
  If a probe may hang, give it a timeout of a few seconds. A hang in Polars
  can take gigabytes in that time.
- The engine's own Polars stays the oracle for the tables, the grids and the
  campaigns.
- Before work depends on a claim about what Polars accepts, refuses or gives,
  probe it in the pinned release. This instruction applies to a claim in an
  issue, a brief, a review or a note. Report a wrong claim. Do not build on it.

## Findings About Polars

Polars' contribution policy requires that the person who files an issue has
run its reproduction. No agent files, comments on or posts to the tracker or the
repository of Polars. The same applies to `gh` and to each tool. No fix goes
upstream.

- A Polars panic or bug met in dageist work becomes one small script in
  `tmp/polars-issues/inbox/` of the main checkout. A worktree does not share
  this folder. The `README.md` there says which number to take and what the
  header of the script holds. Give the script the bounds of any probe. If you
  are not sure of the finding, say so in the header. Then continue your task.
- In tracked files, a Polars bug candidate is a `Known` line that says so and
  cites [#292](https://github.com/bj-data-eng/dageist/issues/292). It never
  cites a `tmp/` script. Name a Polars issue only as the repository guide
  allows, from the one dageist issue that tracks it.
- A report lists the scripts that it adds. For each one, it gives the grid and
  the `Known` line that name the finding.
- By default, do not add a script for a bug of a deprecated form. If the current form
  covers it,
  [omit the deprecated one](../dageist-catalogue/references/omit-a-deprecated-form.md).

One other session turns the scripts into issues, when the user asks for it.
[Prepare a Polars issue](references/prepare-a-polars-issue.md) gives the
procedure, the form of the text and the place of each issue.
