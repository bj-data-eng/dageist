---
name: dageist-polars
description: Work on the Polars that dageist builds - the release pinned in vendor/polars, how it is built, the Python Polars it is compared with - and on findings about Polars itself. Use when moving the pin, changing manifests or build profiles, probing Python Polars, or meeting a Polars panic or bug.
---

# Dageist Polars

The repository guide says what `vendor/polars` is and which checks a change to
a manifest, `Cargo.lock`, `rust-toolchain.toml` or `vendor/polars` runs. The
procedures are in this skill's references; this skill holds what they leave to
judgement:

- [set-up-the-python-oracle.md](references/set-up-the-python-oracle.md): set up
  the verified Python Polars environment.
- [check-builder-results.md](references/check-builder-results.md): check the
  builders' results against Python Polars.
- [check-against-the-release.md](references/check-against-the-release.md):
  check the build against the Polars release.
- [move-polars.md](references/move-polars.md): move Polars to a new release.

## Get The Source In A Worktree

- A new linked worktree starts with an empty `vendor/polars`, and nothing that
  builds Polars can build in it. Fill it from the worktree's root with
  `git submodule update --init vendor/polars`. The download of the pinned
  commit from Polars' repository is a standard step: an agent runs it without
  asking the user. `.gitmodules` keeps it shallow. The submodule's repository
  goes in `.git/worktrees/<name>/modules/polars` of the main checkout.
- Check it with `git submodule status vendor/polars`: the line starts with a
  space and names the pinned commit. A `-` means the folder is empty, and a
  `+` means it holds another commit. A shallow submodule has no tags, so the
  line shows the commit and not the `py-*` tag.
- The worktree builds into its own `target/`; do not point it at the main
  checkout's build cache.

## Build Polars As Its Release Does

- dageist builds Polars with exactly the features, crate patches, dependency
  versions and toolchain of the Python Polars release in `vendor/polars`, so
  the two can be compared. Never choose a subset of Polars' features by what
  the engine needs today. The feature list comes from the release itself, as
  [moving Polars](references/move-polars.md)
  derives it, and is derived again whenever the pin moves.
- A departure from the release's features, crate patches, dependency
  versions or toolchain is the user's decision. The
  [release check](references/check-against-the-release.md)
  lists each expected one with its reason.
- Every profile unwinds on a panic: never build or measure with
  `panic = "abort"`, not even for a build kept only for comparison, since
  Polars' streaming executor and the engine catch panics. Work on the size or
  speed of a build uses strip, LTO, codegen units and the optimisation level
  only.
  [The explanation](../../../docs/explanation.md#how-dageist-is-built) has the
  measurements of each setting.
- After the pin moves, the notes that keep items out of the catalogue in
  [`left_out.rs`](../../../crates/dageist-catalog/src/left_out.rs) are checked
  against the new release: a panic a note records may be fixed.
- A branch's history is rebuilt only with commands that act on commits, such
  as `rebase` and `cherry-pick`, never with a reset, clean or checkout over
  `vendor/polars`. Afterwards the new tip's tree equals the old tip's, and
  `git ls-tree <commit> vendor/polars .gitmodules` shows the same gitlink and
  `.gitmodules` blob in every new commit, and `git submodule status
  vendor/polars` still starts with a space.

## Ask Python Polars

- The oracle is the verified environment that
  [the oracle reference](references/set-up-the-python-oracle.md) sets up
  from the release's wheels.
- `tmp/python` of the main checkout holds the release's Python Polars for
  quick experiments. Installing anything else into it, or deleting it, needs
  the user's approval.
- Run a Python probe with `python -I`, under `pisct run --timeout-seconds N`,
  and ask Polars only [a size you have counted](../dageist-catalogue/SKILL.md#probe-polars-within-a-bound).
  A probe that may hang gets a timeout of a few seconds: a hang in Polars can
  take gigabytes in seconds.
- The engine's own Polars stays the oracle for the tables, the grids and the
  campaigns.
- A claim about what Polars accepts, refuses or gives, in an issue, a brief, a
  review or a note, is probed in the pinned release before work rests on it.
  A claim that is wrong is reported, not built on.

## Findings About Polars

Polars' contribution policy requires whoever files an issue to have run its
reproduction. No agent files, comments on or posts to Polars' tracker or
repository, and no fix is sent upstream.

- A Polars panic or bug met in dageist work becomes a numbered, standalone
  draft script in `tmp/polars-issues/` of the main checkout, which a worktree
  does not share, bounded as any probe is, with a short header comment naming
  the panic and its source location in Polars. The
  work stops there: writing a draft for Polars' tracker is separate work,
  done only when asked.
- Before numbering a new draft, check whether it is already one: the drafts'
  index in `tmp/polars-issues/` and the `Known` lines of the grids.
- In tracked files, a Polars bug candidate is a `Known` line that names it so
  and cites [#292](https://github.com/bj-data-eng/dageist/issues/292); it
  never cites a `tmp/` draft. A Polars issue is named only as the repository
  guide allows, from the one dageist issue that tracks it.
- A report lists each Polars finding it adds, with the grid and `Known` line
  that name it and its draft's number, so that #292 can record it.
- A deprecated form's bug is not drafted by default:
  [omit the form](../dageist-catalogue/references/omit-a-deprecated-form.md) where the
  current form covers it.

## Write A Draft

Only when asked:

- Search Polars' tracker for duplicates, and the fixes merged since the
  release, before writing. Check the draft on the release and on a build of
  Polars' main branch, and recheck its wider claims.
- Keep it short: one minimal main case, at most two minimal supplementary
  cases, a description of two or three short paragraphs (the cause, with its
  file and function, and in one sentence what else it reaches), and a
  one-line expected behavior. Coverage tables, dtype lists, engine tables,
  caveats and reviews stay in local notes.
- The title names the engine, "streaming engine" or "in-memory engine", never
  "default engine": Polars' labeller reads the title.
- The description names related Polars issues and pull requests, dageist's
  earlier reports included. Its last line before the footer that
  `make_ready.py` adds is "Reproduced on <release> and main at
  [<short sha>](https://github.com/pola-rs/polars/commit/<full sha>) (<commit
  date>)."
- The "Log output" field takes the whole stderr of the example run with
  `POLARS_VERBOSE=1`, with the Python traceback cut down to its final error
  line, since its paths show local names.
- The user posts each issue through Polars' issue form, whose template
  applies the triage labels. No agent posts, and nothing is posted with `gh`.
  A prefilled form link makes the form revert to its defaults, so
  `tmp/polars-issues/make_ready.py` of the main checkout writes
  `ready/<name>/`, one file per form field in form order, and
  `ready/<name>.md`, the whole body as it will read.
- Filing is paced so as not to flood Polars' tracker. A held draft is checked
  again on a current main build before it is filed.
